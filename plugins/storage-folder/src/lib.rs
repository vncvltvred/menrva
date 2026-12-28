//! Storage folder, a plugin for the Craft apps (ProCraft and ToonCraft, one file: its manifest's
//! `apps`): the documents, and the time-lapse videos exported, kept in a folder picked on its card
//! as well as in the app, and what changed there brought into the gallery: a folder a sync app
//! keeps in step between devices, say. It is version 2: everything below is its own work, through
//! the app's generic methods (`docs/plugins/v2.md`).
//!
//! - **Documents kept there** (Keep artworks in a folder, told `document.save`): once a document's
//!   saves stop for a while (at most so long after the first, sooner once it is left), it is written
//!   there as one file, the file Share makes (`document.export`, straight into the folder), named
//!   after it and renamed with it (the file there renamed, never a second written). Whether it
//!   changed goes by its revision, what it holds, not by its being saved: one opened and left as it
//!   was isn't written again. A file there that changed since it was written (another device wrote
//!   it) is never written over: unchanged here, the document waits for it to come in; changed here
//!   too, it goes under a name of its own beside it. Nor is a file it never wrote, or one taken away
//!   from there (or renamed on another device), put back unless the document changed here since.
//! - **Videos put there** (Save time-lapse videos there, told `export.done`): the copy the app hands
//!   it goes there too (`files.copy`), a time-lapse named after its document with `time-lapse`
//!   after it, another video (an animation's, in an app that has them) as the app named it.
//! - **Files brought in** (Bring in changes from the folder, told `gallery.open`): a document's file
//!   there that changed since it was last written or read comes into the gallery
//!   (`gallery.import`): in its document's place if that didn't change meanwhile (and isn't open),
//!   else beside it as a copy; one the gallery never had, or deleted before it changed there, comes
//!   in as a new document. A file renamed there as it was (another device's document renamed) is
//!   followed, not brought in again.
//!
//! Nothing there is ever taken away: the app's way into a folder has no way to. What it wrote and
//! read is noted with the folder (`files.note`), read leniently and written whole; the app drops the
//! notes when another folder is chosen. Notes the app kept for the folder before this was a plugin
//! of its own read the same. A folder that can't be reached is told once, until it can be again.

mod notes;

use procraft_plugin::files::{FolderFile, Place};
use procraft_plugin::gallery::{self, Document};
use procraft_plugin::serde_json::{Map, Value, json};
use procraft_plugin::{Error, LogLevel, Plugin, call, events, files, timers, ui};

use notes::{Notes, Plan, Record, Stamp};

/// Its card's controls, by their keys: the folder (granted to it under this key), and the three
/// features.
const FOLDER: &str = "folder";
const KEEP_ARTWORKS: &str = "keep_artworks";
const KEEP_VIDEOS: &str = "keep_videos";
const BRING_IN: &str = "bring_in";

/// How long a document waits after its last save, after it is left, at most after its first save
/// waiting, and before one that was busy is looked at again; milliseconds.
const SETTLE: u32 = 10_000;
const LEFT: u32 = 5_000;
const LONGEST: u32 = 120_000;
const AGAIN: u32 = 2_000;
/// How many times a document is tried again when it was busy each time it was looked at.
const MOST_TRIES: u32 = 30;
/// What a copy brought in beside a document changed on both sides is named after it with, and a
/// video put there after its document.
const COPY_NAMED: &str = "from folder";
const VIDEO_NAMED: &str = "time-lapse";
/// The exports put there (`export.done`'s `kind`): a time-lapse video, and any other video.
const TIME_LAPSE: &str = "time-lapse";
const VIDEO_KINDS: [&str; 2] = [TIME_LAPSE, "video"];
/// What it says, once, when its folder can't be reached, until it can be again.
const fn message(source: &'static str) -> &'static str {
    source
}

const UNREACHABLE: &str =
    message("The storage folder can't be reached. Pick the folder again on its card to keep using it.");

const IMPORT_RECEIPT_PENDING: &str = message(
    "An artwork was brought in, but its storage folder receipt couldn't be saved. Further imports are paused while it is confirmed.",
);

/// A document saved since it was last written there: the timers any of which writes it (its
/// last save's, its first's at the longest, its leaving's, a try again's), and how many times it
/// was tried.
struct Waiting {
    document: String,
    settle: Option<u64>,
    others: Vec<u64>,
    tries: u32,
}

/// What a document's turn came to.
#[derive(Debug, PartialEq)]
enum Outcome {
    Done,
    /// Not now: something under way on it.
    NotNow,
    Failed,
}

/// The exact local note and grant that the app observed, not a provider's timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NoteVersion {
    generation: String,
    revision: String,
}

impl NoteVersion {
    fn read(reply: &Value) -> Option<Self> {
        Some(Self {
            generation: reply.get("generation")?.as_str().filter(|s| !s.is_empty())?.to_owned(),
            revision: reply.get("revision")?.as_str().filter(|s| !s.is_empty())?.to_owned(),
        })
    }
}

struct ObservedNotes {
    notes: Notes,
    version: Option<NoteVersion>,
}

/// A successful Gallery publication whose one historical receipt is still unconfirmed.
/// Volatile on purpose: a crash/restart is not a durable transaction or retry journal.
struct PendingImport {
    name: String,
    record: Record,
    before: Option<NoteVersion>,
    warned: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum PendingDecision {
    Confirmed,
    RetryNote,
    DifferentChoice,
    Uncertain,
}

impl PendingImport {
    fn decision(&self, current: &ObservedNotes) -> PendingDecision {
        let (Some(before), Some(now)) = (&self.before, &current.version) else {
            return PendingDecision::Uncertain;
        };
        if before.generation != now.generation {
            return PendingDecision::DifferentChoice;
        }
        if current.notes.files.get(&self.name) == Some(&self.record) {
            return PendingDecision::Confirmed;
        }
        if before == now { PendingDecision::RetryNote } else { PendingDecision::Uncertain }
    }
}

#[derive(Default)]
struct StorageFolder {
    settings: Map<String, Value>,
    waiting: Vec<Waiting>,
    /// Told that the folder can't be reached, since it was last reached.
    told: bool,
    /// The extensions of the files the app brings in as documents.
    documents: Vec<String>,
    /// At most one failed receipt: stop the import loop as soon as one publication lacks it.
    pending_import: Option<PendingImport>,
}

fn log(level: LogLevel, text: &str) {
    procraft_plugin::log(level, text);
}

impl StorageFolder {
    fn on(&self, key: &str) -> bool {
        self.settings.get(key).and_then(Value::as_bool) == Some(true)
    }

    /// Whether `feature` is on, with a folder picked.
    fn working(&self, feature: &str) -> bool {
        self.on(feature) && self.on(FOLDER)
    }

    /// Told what each feature needs, and nothing else: a feature off costs nothing.
    fn subscribe(&self) {
        let wanted = [
            (events::DOCUMENT_SAVE, KEEP_ARTWORKS),
            (events::DOCUMENT_CLOSE, KEEP_ARTWORKS),
            (events::EXPORT_DONE, KEEP_VIDEOS),
            (events::GALLERY_OPEN, BRING_IN),
        ];
        // (one at a time: an app without one of them never tells it)
        for (event, feature) in wanted {
            let _ = if self.on(feature) { events::subscribe(&[event]) } else { events::unsubscribe(&[event]) };
        }
    }

    /// The folder reached: the next time it can't be, it is told again.
    fn reached(&mut self) {
        self.told = false;
    }

    /// The folder couldn't be reached: told once, until it is reached again.
    fn unreachable(&mut self, why: &Error) {
        log(LogLevel::Warning, &format!("the folder: {why}"));
        if !std::mem::replace(&mut self.told, true) {
            let _ = ui::notice(UNREACHABLE);
        }
    }

    /// What a call on the folder that failed with `e` comes to: told if it can't be reached.
    fn failed(&mut self, what: &str, e: &Error) {
        if e.code == "unreachable" {
            self.unreachable(e);
        } else {
            log(LogLevel::Warning, &format!("{what}: {e}"));
        }
    }

    /// The folder's files, the folder reached or told.
    fn list(&mut self) -> Option<Vec<FolderFile>> {
        match files::folder_list(FOLDER) {
            Ok(listed) => {
                let mut names = std::collections::HashSet::new();
                if listed.iter().any(|entry| !names.insert(entry.name.to_ascii_lowercase())) {
                    log(LogLevel::Warning, "ambiguous names in storage folder; no sync operation attempted");
                    return None;
                }
                self.reached();
                Some(listed)
            }
            Err(e) => {
                self.failed("listing the folder", &e); // i18n: literal
                None
            }
        }
    }

    fn notes(&self) -> Option<Notes> {
        match files::note(FOLDER) {
            Ok(note) => {
                let checked = Notes::checked(&note);
                if checked.is_none() { log(LogLevel::Warning, "invalid storage folder receipt; sync refused"); }
                checked
            }
            Err(e) => { log(LogLevel::Warning, &format!("reading folder receipt: {e}")); None }
        }
    }

    fn keep_notes(&self, notes: &Notes) -> bool {
        match files::set_note(FOLDER, &notes.to_json()) {
            Ok(()) => true,
            Err(e) => { log(LogLevel::Warning, &format!("noting the folder: {e}")); false }
        }
    }

    /// The optional host state has a generation and exact note revision. Older hosts still
    /// support ordinary notes, but cannot safely confirm a delayed retry across messages.
    fn observe_import_notes(&self) -> Option<ObservedNotes> {
        match call("files.note_state", &json!({ "folder": FOLDER })) {
            Ok(reply) => {
                let checked = reply.get("note").and_then(Notes::checked);
                if checked.is_none() {
                    // i18n: literal — plugin log.
                    log(LogLevel::Warning, "invalid storage folder receipt; sync refused");
                }
                let version = match (reply.get("generation"), reply.get("revision")) {
                    (Some(Value::Null), Some(Value::Null)) => None,
                    _ => match NoteVersion::read(&reply) {
                        Some(version) => Some(version),
                        None => {
                            // i18n: literal — plugin log.
                            log(LogLevel::Warning, "invalid storage folder receipt version; sync refused");
                            return None;
                        }
                    },
                };
                checked.map(|notes| ObservedNotes { notes, version })
            }
            Err(e) if e.code == "unknown_method" => self.notes().map(|notes| ObservedNotes { notes, version: None }),
            Err(e) => {
                // i18n: literal — plugin log.
                log(LogLevel::Warning, &format!("reading folder receipt state: {e}"));
                None
            }
        }
    }

    /// A new host writes only over the exact previously observed local receipt; an old host's
    /// ordinary write is kept for compatibility on the first attempt, never used for a retry.
    fn write_import_notes(
        notes: &Notes,
        version: Option<&NoteVersion>,
    ) -> procraft_plugin::Result<Option<NoteVersion>> {
        let note = notes.to_json();
        if Notes::checked(&note).is_none() {
            // i18n: literal — plugin protocol diagnostic.
            return Err(Error { code: "refused".into(), message: "invalid resulting folder receipt".into() });
        }
        let Some(before) = version else {
            files::set_note(FOLDER, &note)?;
            return Ok(None);
        };
        let reply = call(
            "files.set_note_checked",
            &json!({
                "folder": FOLDER,
                "generation": before.generation,
                "expected_revision": before.revision,
                "note": note,
            }),
        )?;
        let after =
            NoteVersion::read(&reply).filter(|after| after.generation == before.generation).ok_or_else(|| {
                // i18n: literal — plugin protocol diagnostic.
                let why = "the written folder receipt is unconfirmed";
                Error { code: "bad_reply".into(), message: why.into() }
            })?;
        Ok(Some(after))
    }

    /// Retry the receipt only, not the import. A changed note must not silently be overwritten,
    /// and a differently granted folder must never receive a pending receipt from its predecessor.
    fn reconcile_pending_import(&mut self, observed: &mut ObservedNotes) -> bool {
        let Some(pending) = self.pending_import.as_mut() else { return true };
        match pending.decision(observed) {
            PendingDecision::Confirmed | PendingDecision::DifferentChoice => {
                self.pending_import = None;
                true
            }
            PendingDecision::RetryNote => {
                let mut next = observed.notes.clone();
                next.files.insert(pending.name.clone(), pending.record.clone());
                match Self::write_import_notes(&next, observed.version.as_ref()) {
                    Ok(version) => {
                        observed.notes = next;
                        observed.version = version;
                        self.pending_import = None;
                        true
                    }
                    Err(e) => {
                        if !std::mem::replace(&mut pending.warned, true) {
                            // i18n: literal — plugin log.
                            let why = format!("the imported artwork's receipt still couldn't be kept: {e}");
                            log(LogLevel::Warning, &why);
                        }
                        false
                    }
                }
            }
            PendingDecision::Uncertain => {
                if !std::mem::replace(&mut pending.warned, true) {
                    // i18n: literal — plugin log.
                    let why = "the imported artwork's previous receipt or grant is unconfirmed; import retry refused";
                    log(LogLevel::Warning, why);
                }
                false
            }
        }
    }

    // ---- documents kept there

    /// Document `document` was saved: written there once its saves stop for a while.
    fn saved(&mut self, document: &str) {
        let after = |ms: u32| timers::after(ms).ok();
        match self.waiting.iter_mut().find(|w| w.document == document) {
            Some(waiting) => {
                if let Some(timer) = waiting.settle.take() {
                    let _ = timers::cancel(timer);
                }
                waiting.settle = after(SETTLE);
            }
            None => {
                let (settle, longest) = (after(SETTLE), after(LONGEST));
                let others = longest.into_iter().collect();
                self.waiting.push(Waiting { document: document.to_owned(), settle, others, tries: 0 });
            }
        }
    }

    /// Document `document` was left: what waits for it goes before long.
    fn left(&mut self, document: &str) {
        if let Some(waiting) = self.waiting.iter_mut().find(|w| w.document == document) {
            waiting.others.extend(timers::after(LEFT).ok());
        }
    }

    /// Timer `timer` came: the document it waits for written there, tried again before long if it
    /// was busy.
    fn timer_came(&mut self, timer: u64) {
        let Some(at) = self.waiting.iter().position(|w| w.settle == Some(timer) || w.others.contains(&timer)) else {
            return;
        };
        let waiting = self.waiting.remove(at);
        for other in waiting.settle.iter().chain(&waiting.others).filter(|t| **t != timer) {
            let _ = timers::cancel(*other);
        }
        if self.keep(&waiting.document) == Outcome::NotNow && waiting.tries < MOST_TRIES {
            // saved again meanwhile: that one waits, as soon as this would have
            let again = timers::after(AGAIN).ok();
            match self.waiting.iter_mut().find(|w| w.document == waiting.document) {
                Some(newer) => newer.others.extend(again),
                None => self.waiting.push(Waiting {
                    document: waiting.document,
                    settle: None,
                    others: again.into_iter().collect(),
                    tries: waiting.tries + 1,
                }),
            }
        }
    }

    /// Document `id` written there as the file Share makes, if it changed since it last was.
    fn keep(&mut self, id: &str) -> Outcome {
        if !self.working(KEEP_ARTWORKS) {
            return Outcome::Done;
        }
        if self.pending_import.is_some() {
            let Some(mut observed) = self.observe_import_notes() else { return Outcome::NotNow };
            if !self.reconcile_pending_import(&mut observed) {
                return Outcome::NotNow;
            }
        }
        let document = match gallery::get(id) {
            Ok(Some(document)) => document,
            // gone, or never saved
            Ok(None) => return Outcome::Done,
            Err(e) if e.code == "unsupported" => return Outcome::NotNow,
            Err(e) => {
                log(LogLevel::Warning, &format!("finding {id}: {e}"));
                return Outcome::Failed;
            }
        };
        let Some(listing) = self.list() else { return Outcome::Failed };
        let Some(read) = self.notes() else { return Outcome::Failed };
        let mut notes = read.clone();
        let base = document.file_name.clone();
        let (file, named) = match notes.file_for(&listing, id, &base, &document.extension, &document.revision) {
            Plan::Nothing => {
                if notes != read && !self.keep_notes(&notes) { return Outcome::Failed; }
                return Outcome::Done;
            }
            Plan::Write(file) => (file, base),
            Plan::Rename { from, to, was } => match files::folder_rename(FOLDER, &from, &to) {
                Ok(entry) => {
                    log(LogLevel::Info, &format!("{from} renamed {} in the folder", entry.name));
                    if let Some(mut record) = notes.files.remove(&from) {
                        record.stamp = Some(Stamp::of(&entry));
                        notes.files.insert(entry.name.clone(), record);
                    }
                    if !self.keep_notes(&notes) { return Outcome::Failed; }
                    (entry.name, base)
                }
                Err(e) if e.code == "unreachable" => {
                    self.unreachable(&e);
                    return Outcome::Failed;
                }
                // a folder that can't rename it: written on under the name it has, never as a
                // second file (and renamed when it next can be)
                Err(e) => {
                    log(LogLevel::Warning, &format!("renaming {from} in the folder: {e}"));
                    (from, was)
                }
            },
        };
        match export_fingerprinted(id, &Place::Folder(FOLDER.to_owned(), file)) {
            Ok((written, sha256)) => {
                log(LogLevel::Info, &format!("{} kept in the folder", written.name));
                let record = Record {
                    stamp: Some(Stamp { size: written.size, modified: written.modified }),
                    sha256,
                    artwork: Some(id.to_owned()),
                    // what it was as the plan was made, before it was written: saved again
                    // meanwhile, it counts as changed
                    revision: Some(document.revision),
                    named: Some(named),
                    video: false,
                };
                notes.files.insert(written.name, record);
                if self.keep_notes(&notes) { Outcome::Done } else { Outcome::Failed }
            }
            Err(e) if e.code == "busy" => Outcome::NotNow,
            Err(e) => {
                self.failed("writing a document into the folder", &e); // i18n: literal
                Outcome::Failed
            }
        }
    }

    // ---- videos put there

    /// A video exported, handed over as `file` in its own folder: put in the folder, over the one
    /// put there before under its name if that is as it was put, else under a name of its own;
    /// then let go of. A time-lapse goes under its document's name with `time-lapse` after it,
    /// any other video (an animation's) under the name the app gave it.
    fn exported(&mut self, fields: &Value) {
        let text = |key: &str| fields.get(key).and_then(Value::as_str).map(str::to_owned);
        let Some(file) = text("file") else { return };
        let kind = text("kind").unwrap_or_default();
        if VIDEO_KINDS.contains(&kind.as_str()) && self.working(KEEP_VIDEOS) {
            let named = text("file_name").or_else(|| text("name")).unwrap_or_else(|| "Untitled".to_owned());
            let base = if kind == TIME_LAPSE { format!("{named} {VIDEO_NAMED}") } else { named };
            let ext = text("extension").unwrap_or_else(|| "mp4".to_owned());
            self.keep_video(&file, &base, &ext);
        }
        let _ = files::delete(&file);
    }

    fn keep_video(&mut self, file: &str, base: &str, ext: &str) {
        let Some(listing) = self.list() else { return };
        let Some(mut notes) = self.notes() else { return };
        let first = format!("{base}.{ext}");
        let ours = notes.files.get(&first).is_some_and(|r| r.video)
            && listing.iter().find(|e| e.name == first).is_none_or(|e| notes.unchanged(e));
        let to =
            if ours || !notes.taken(&listing, &first) { first } else { notes.fresh_name(&listing, base, " ", ext) };
        match files::copy(&Place::Own(file.to_owned()), &Place::Folder(FOLDER.to_owned(), to)) {
            Ok(entry) => {
                let record = Record { stamp: Some(Stamp::of(&entry)), video: true, ..Record::default() };
                notes.files.insert(entry.name, record);
                self.keep_notes(&notes);
            }
            Err(e) => self.failed("putting a video in the folder", &e), // i18n: literal
        }
    }

    // ---- files brought in

    /// The gallery opened: the documents' files in the folder that changed since they were last
    /// written or read, or that it never had, come in.
    fn bring_in(&mut self) {
        if !self.working(BRING_IN) {
            return;
        }
        let Some(listing) = self.list() else { return };
        let documents: Vec<Document> = match gallery::list() {
            Ok(documents) => documents,
            Err(e) => {
                log(LogLevel::Warning, &format!("reading the gallery: {e}"));
                return;
            }
        };
        let Some(mut observed) = self.observe_import_notes() else { return };
        if !self.reconcile_pending_import(&mut observed) {
            return;
        }
        let mut notes = observed.notes.clone();
        let theirs: Vec<&FolderFile> = listing.iter().filter(|e| self.brings(&e.name)).collect();
        notes.follow_renames(&listing, &theirs, |entry| {
            let proof = call("files.fingerprint", &json!({ "folder": FOLDER, "path": entry.name })).ok()?;
            let hash = proof.get("sha256").and_then(Value::as_str)?;
            (proof.get("name").and_then(Value::as_str) == Some(entry.name.as_str())
                && proof.get("size").and_then(Value::as_u64) == Some(entry.size)
                && proof.get("modified").and_then(Value::as_i64) == Some(entry.modified)
                && notes::valid_sha256(hash)).then(|| hash.to_owned())
        });
        if notes != observed.notes {
            match Self::write_import_notes(&notes, observed.version.as_ref()) {
                Ok(version) => observed.version = version,
                Err(e) => {
                    self.failed("noting a folder rename", &e); // i18n: literal
                    return;
                }
            }
        }
        for entry in theirs {
            if notes.unchanged(entry) {
                continue;
            }
            let record = notes.files.get(&entry.name).cloned().unwrap_or_default();
            let local = record.artwork.as_deref().and_then(|id| documents.iter().find(|d| d.document == id));
            // the gallery's copy, if it is as it was when the two were the same (what it holds, not
            // its being saved since), and isn't open
            let unchanged = local.is_some_and(|d| {
                !d.revision.is_empty() && record.revision.as_deref() == Some(d.revision.as_str()) && !d.open
            });
            let from = Place::Folder(FOLDER.to_owned(), entry.name.clone());
            // changed on both sides: both kept, what came as a copy beside the gallery's
            let beside = |old: &Document| {
                import_fingerprinted(entry, &from, FolderImport::Beside(&old.document), Some(COPY_NAMED))
                    .map(|(_, sha256)| Record { stamp: Some(Stamp::of(entry)), sha256, ..record.clone() })
            };
            let made = match (local, unchanged) {
                // newer there, the same here: it comes in over the gallery's copy, in its place;
                // opened or changed as the file was read (a big one takes a while), both are kept
                (Some(old), true) => match import_fingerprinted(
                    entry,
                    &from,
                    FolderImport::Replace {
                        document: &old.document,
                        expected_revision: &old.revision,
                        expected_stack: old.stack.as_deref(),
                    },
                    None,
                ) {
                    Err(e) if checked_refusal_can_keep_beside(&e) => beside(old),
                    made => made.map(|(new, sha256)| brought_record(entry, &new, sha256)),
                },
                (Some(old), false) => beside(old),
                // one the gallery doesn't have
                (None, _) => import_fingerprinted(entry, &from, FolderImport::New, None)
                    .map(|(new, sha256)| brought_record(entry, &new, sha256)),
            };
            match made {
                Ok(record) => {
                    notes.files.insert(entry.name.clone(), record.clone());
                    match Self::write_import_notes(&notes, observed.version.as_ref()) {
                        Ok(version) => observed.version = version,
                        Err(e) => {
                            // The import returned its actual publication. Keep that historical
                            // receipt and stop rather than bringing the same file in a second time.
                            self.pending_import = Some(PendingImport {
                                name: entry.name.clone(),
                                record,
                                before: observed.version.clone(),
                                warned: false,
                            });
                            self.failed("noting an imported artwork", &e); // i18n: literal
                            let _ = ui::notice(IMPORT_RECEIPT_PENDING);
                            break;
                        }
                    }
                }
                Err(e) if e.code == "unreachable" => {
                    self.unreachable(&e);
                    break;
                }
                Err(e) => log(LogLevel::Warning, &format!("bringing {} in from the folder: {e}", entry.name)),
            }
        }
    }

    /// Whether a file named `name` is one the app brings in as a document.
    fn brings(&self, name: &str) -> bool {
        let ext = name.rsplit_once('.').map(|(_, x)| x.to_lowercase());
        !name.starts_with('.') && ext.is_some_and(|x| self.documents.contains(&x))
    }
}

// Optional host reply fields deliberately use the existing raw SDK capability: older hosts omit
// them, and every unrelated bundled plugin retains its existing SDK/source receipt.
fn export_fingerprinted(id: &str, to: &Place) -> procraft_plugin::Result<(procraft_plugin::document::Exported, Option<String>)> {
    let reply = call("document.export", &json!({ "document": id, "format": "document", "to": to.to_json() }))?;
    let sha256 = reply.get("sha256").and_then(Value::as_str).filter(|s| notes::valid_sha256(s)).map(str::to_owned);
    let exported = procraft_plugin::serde_json::from_value(reply)
        .map_err(|e| Error { code: "bad_reply".into(), message: e.to_string() })?;
    Ok((exported, sha256))
}

/// Destructive replacement always includes the revision and actual parent used to decide that
/// the local artwork was unchanged. A later move is a user action, not a new baseline.
enum FolderImport<'a> {
    New,
    Beside(&'a str),
    Replace { document: &'a str, expected_revision: &'a str, expected_stack: Option<&'a str> },
}

fn import_request(from: &Place, placing: FolderImport<'_>, suffix: Option<&str>) -> (&'static str, Value) {
    let mut args = from.to_json();
    let method = match placing {
        FolderImport::New => "gallery.import",
        FolderImport::Beside(id) => {
            args["beside"] = json!(id);
            "gallery.import"
        }
        FolderImport::Replace { document, expected_revision, expected_stack } => {
            args["replace"] = json!(document);
            args["expected_revision"] = json!(expected_revision);
            // Explicit null binds the root; omission would allow an unchecked parent.
            args["expected_stack"] = json!(expected_stack);
            "gallery.import_checked_at"
        }
    };
    if let Some(suffix) = suffix {
        args["suffix"] = json!(suffix);
    }
    (method, args)
}

/// A busy original before publication, or an older host without the checked method, is safe to
/// preserve as a sibling copy. A retained or otherwise uncertain outcome is not safe to retry.
fn checked_refusal_can_keep_beside(error: &Error) -> bool {
    matches!(error.code.as_str(), "busy" | "unknown_method")
}

fn import_fingerprinted(
    entry: &FolderFile,
    from: &Place,
    placing: FolderImport<'_>,
    suffix: Option<&str>,
) -> procraft_plugin::Result<(Document, Option<String>)> {
    let (method, args) = import_request(from, placing, suffix);
    let reply = call(method, &args)?;
    let sha256 = if reply.get("source_size").and_then(Value::as_u64) == Some(entry.size) {
        reply.get("source_sha256").and_then(Value::as_str).filter(|s| notes::valid_sha256(s)).map(str::to_owned)
    } else {
        None
    };
    let new = procraft_plugin::serde_json::from_value(reply)
        .map_err(|e| Error { code: "bad_reply".into(), message: e.to_string() })?;
    Ok((new, sha256))
}

/// What is noted of the folder's file `entry` once it came in as document `new`: the two the same
/// as they are now.
fn brought_record(entry: &FolderFile, new: &Document, sha256: Option<String>) -> Record {
    Record {
        stamp: Some(Stamp::of(entry)),
        sha256,
        artwork: Some(new.document.clone()),
        revision: Some(new.revision.clone()),
        named: Some(new.file_name.clone()),
        video: false,
    }
}

impl Plugin for StorageFolder {
    fn start(&mut self) -> procraft_plugin::Result<()> {
        let info = call("app.info", &Value::Null)?;
        let listed = info.get("document_extensions").and_then(Value::as_array);
        self.documents = listed.into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect();
        self.settings = ui::setting_values()?;
        self.subscribe();
        Ok(())
    }

    fn event(&mut self, event: &str, fields: Value) {
        let document = fields.get("document").and_then(Value::as_str);
        match (event, document) {
            (events::DOCUMENT_SAVE, Some(document)) if self.on(KEEP_ARTWORKS) => self.saved(document),
            (events::DOCUMENT_CLOSE, Some(document)) => self.left(document),
            (events::EXPORT_DONE, _) => self.exported(&fields),
            (events::GALLERY_OPEN, _) => self.bring_in(),
            _ => {}
        }
    }

    fn setting(&mut self, key: &str, value: Value) {
        // another folder (or none): its own told afresh
        if key == FOLDER {
            self.told = false;
            // An explicit clear abandons that grant. A true setting may be the same choice
            // relabelled; retain the pending receipt until its actual generation is checked.
            if value.as_bool() == Some(false) {
                self.pending_import = None;
            }
            for waiting in self.waiting.drain(..) {
                for timer in waiting.settle.into_iter().chain(waiting.others) { let _ = timers::cancel(timer); }
            }
        }
        self.settings.insert(key.to_owned(), value);
        self.subscribe();
    }

    fn timer(&mut self, timer: u64) {
        self.timer_came(timer);
    }
}

procraft_plugin::export!(StorageFolder);

#[cfg(test)]
mod pending_import_tests {
    use super::*;

    fn version(generation: &str, revision: &str) -> Option<NoteVersion> {
        Some(NoteVersion { generation: generation.into(), revision: revision.into() })
    }

    #[test]
    fn successful_import_receipt_retries_only_on_the_same_exact_prior_note() {
        let record = Record {
            stamp: Some(Stamp { size: 99, modified: 7 }),
            artwork: Some("published".into()),
            revision: Some("11".into()),
            ..Record::default()
        };
        let pending = PendingImport {
            name: "Incoming.doc".into(),
            record: record.clone(),
            before: version("choice-1", "prior-note"),
            warned: false,
        };
        let mut observed = ObservedNotes { notes: Notes::default(), version: version("choice-1", "prior-note") };
        assert_eq!(pending.decision(&observed), PendingDecision::RetryNote);
        observed.version = version("choice-1", "different-raw-note");
        assert_eq!(pending.decision(&observed), PendingDecision::Uncertain);
        observed.notes.files.insert(pending.name.clone(), record);
        assert_eq!(pending.decision(&observed), PendingDecision::Confirmed);
        observed.version = version("choice-2", "prior-note");
        assert_eq!(pending.decision(&observed), PendingDecision::DifferentChoice);
        observed.version = None;
        assert_eq!(pending.decision(&observed), PendingDecision::Uncertain);
        let unknown = PendingImport { before: None, ..pending };
        observed.version = version("choice-1", "prior-note");
        assert_eq!(unknown.decision(&observed), PendingDecision::Uncertain);
    }
}

#[cfg(test)]
mod checked_import_tests {
    use super::*;

    #[test]
    fn checked_replacement_request_always_names_the_observed_revision_and_parent() {
        let from = Place::Folder("picked".into(), "Source.doc".into());
        for stack in [None, Some("stack-a")] {
            let (method, args) = import_request(
                &from,
                FolderImport::Replace { document: "a1", expected_revision: "opaque-old:7", expected_stack: stack },
                None,
            );
            assert_eq!(method, "gallery.import_checked_at");
            assert_eq!(
                args,
                json!({
                    "folder": "picked", "path": "Source.doc", "replace": "a1",
                    "expected_revision": "opaque-old:7", "expected_stack": stack
                })
            );
            assert!(args.get("expected_stack").is_some());
        }
        let (method, args) = import_request(&from, FolderImport::Beside("a1"), Some(COPY_NAMED));
        assert_eq!(method, "gallery.import");
        assert_eq!(
            args,
            json!({
                "folder": "picked", "path": "Source.doc", "beside": "a1", "suffix": COPY_NAMED
            })
        );
        let (method, args) = import_request(&from, FolderImport::New, None);
        assert_eq!(method, "gallery.import");
        assert_eq!(args, from.to_json());
    }

    #[test]
    fn only_known_prepublication_checked_refusals_may_fall_back_to_a_copy() {
        for (code, allowed) in [
            ("busy", true),
            ("unknown_method", true),
            ("retained", false),
            ("refused", false),
            ("unsupported", false),
            ("not_found", false),
            ("bad_reply", false),
        ] {
            assert_eq!(checked_refusal_can_keep_beside(&Error { code: code.into(), message: String::new() }), allowed);
        }
    }
}
