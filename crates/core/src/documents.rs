//! The artworks as version 2 plugins reach them (`gallery.list`, `document.export`,
//! `gallery.import`: the shared host's `documents`): each listed with what it holds as text (its
//! revision), written out as Share writes its package, and packages brought in as the gallery's
//! Import brings them, new, beside one, or in one's place.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use craft_plugin_host::documents::{DocumentAccess, DocumentEntry, DocumentError, Exported, Naming, Placing};

use crate::CanvasSession;
use crate::folders::{self, BROUGHT_EXTENSIONS, PACKAGE_EXTENSION, artwork_name, folder_name, revision_of};
use crate::gallery::{ArtworkStore, GalleryEntry};

/// The artworks, as plugin calls reach them: the gallery the app shows (`folders` knows where it
/// is), and the artwork open (a plugin's "the one open").
pub(crate) struct AppDocuments<'a> {
    pub(crate) folders: &'a folders::Folders,
    pub(crate) open: Option<Arc<CanvasSession>>,
}

/// When the file at `path` was last changed, milliseconds since 1970.
fn modified_ms(path: &Path) -> i64 {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let since = modified.and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok());
    since.map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The artwork in `dir` (in stack `stack`, if it is in one) as a plugin is told it; none while it
/// has no file.
fn entry(dir: &Path, stack: Option<&Path>) -> Option<DocumentEntry> {
    let revision = revision_of(dir)?;
    let name = artwork_name(dir);
    Some(DocumentEntry {
        document: folder_name(dir),
        file_name: crate::project::export_file_name(name.clone(), true),
        name,
        extension: PACKAGE_EXTENSION.to_owned(),
        revision,
        open: folders::is_open(dir),
        stack: stack.map(folder_name),
        modified_ms: modified_ms(&dir.join("artwork.json")),
    })
}

/// Why nothing is brought in over an artwork a session has.
fn in_use() -> DocumentError {
    DocumentError::Busy("it is open".into())
}

/// Publication already crossed the import's custody boundary. Keep the actual document ID even
/// if its placement or final Gallery receipt can no longer be confirmed at the original path.
fn retained(dir: &Path, why: &str) -> DocumentError {
    DocumentError::Retained(format!(
        // i18n: literal — plugin protocol diagnostic for its author
        "{why}; imported document `{}` was already published and was not removed by the import. Review Gallery before retrying",
        folder_name(dir),
    ))
}

/// Unlike the legacy first-match lookup, a checked destructive replacement has no authority
/// when the same ID occurs more than once. Inspect each potential direct member, without
/// following linked stack/member directories or treating enumeration errors as absence.
fn checked_original(root: &Path, id: &str) -> Result<PathBuf, DocumentError> {
    use std::fs;
    use std::io::ErrorKind;

    if id.is_empty() || id.contains(['/', '\\']) || id == "." || id == ".." {
        // i18n: literal — plugin protocol diagnostic.
        return Err(DocumentError::NotFound(format!("no artwork `{id}`")));
    }
    let uncertain = || {
        // i18n: literal — plugin protocol diagnostic for its author.
        DocumentError::Failed("the original artwork's unique Gallery location could not be confirmed".into())
    };
    let mut found = None;
    let mut consider = |path: PathBuf| -> Result<(), DocumentError> {
        let member = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(uncertain()),
        };
        if member.file_type().is_symlink() {
            return Err(uncertain());
        }
        if !member.is_dir() {
            return Ok(());
        }
        let saved = match fs::symlink_metadata(path.join("artwork.json")) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(uncertain()),
        };
        if !saved.file_type().is_file() || found.is_some() {
            return Err(uncertain());
        }
        found = Some(path);
        Ok(())
    };
    consider(root.join(id))?;
    for child in fs::read_dir(root).map_err(|_| uncertain())? {
        let child = child.map_err(|_| uncertain())?;
        if child.file_type().map_err(|_| uncertain())?.is_dir() && !crate::gallery::is_deleted(&child.path()) {
            consider(child.path().join(id))?;
        }
    }
    // i18n: literal — plugin protocol diagnostic.
    found.ok_or_else(|| DocumentError::NotFound(format!("no artwork `{id}`")))
}

/// Compare the actual direct member's parent with the earlier listed stack ID. Do not construct
/// a path from the plugin's input or compare a mutable stack display name.
fn matches_checked_parent(root: &Path, member: &Path, expected_stack: Option<&str>) -> bool {
    let Some(parent) = member.parent() else { return false };
    match expected_stack {
        None => parent == root,
        Some(id) => parent.parent() == Some(root) && parent.file_name().and_then(|name| name.to_str()) == Some(id),
    }
}

fn original_moved() -> DocumentError {
    // i18n: literal — plugin protocol diagnostic for its author.
    DocumentError::Busy("it moved from the expected Gallery location".into())
}

impl AppDocuments<'_> {
    fn store(&self) -> Option<ArtworkStore> {
        self.folders.gallery().map(ArtworkStore::reading)
    }

    /// The folder of the artwork `id`: in the gallery, or open.
    fn find(&self, id: &str) -> Option<PathBuf> {
        let root = self.folders.gallery();
        root.and_then(|root| folders::find_artwork(&root, id)).or_else(|| folders::open_dir_named(id))
    }
}

impl DocumentAccess for AppDocuments<'_> {
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError> {
        let store = self.store().ok_or_else(|| DocumentError::Unsupported("the gallery wasn't read yet".into()))?;
        let mut listed = Vec::new();
        for shown in store.list(None) {
            match shown {
                GalleryEntry::Artwork { artwork } => listed.extend(entry(Path::new(&artwork.dir), None)),
                GalleryEntry::Stack { dir, artworks, .. } => {
                    let stack = Path::new(&dir);
                    listed.extend(artworks.iter().filter_map(|a| entry(Path::new(&a.dir), Some(stack))));
                }
            }
        }
        Ok(listed)
    }

    fn export(&self, document: Option<&str>, _format: &str, to: &Path) -> Result<Exported, DocumentError> {
        let dir = match document {
            Some(id) => self.find(id).ok_or_else(|| DocumentError::NotFound(format!("no artwork `{id}`")))?,
            None => {
                let open = self.open.as_ref().ok_or_else(|| DocumentError::NotFound("no artwork is open".into()))?;
                folders::dir_of(open)
                    .ok_or_else(|| DocumentError::NotFound("the artwork open isn't saved yet".into()))?
            }
        };
        // what it is as saved, before the package is made: one saved again meanwhile counts as
        // changed, so it is never taken for the package's
        let revision = revision_of(&dir).ok_or_else(|| DocumentError::NotFound("it isn't saved yet".into()))?;
        let session = folders::session_of(&dir);
        // (made from the artwork open, one that changed as it was read is tried again)
        let live = session.as_ref().is_some_and(|s| s.shows_canvas());
        match self.folders.maker().make(session, &dir, to) {
            Ok(true) => Ok(Exported { revision, extension: PACKAGE_EXTENSION.to_owned() }),
            Ok(false) => Err(DocumentError::Busy("something under way on it".into())),
            Err(e) if live => Err(DocumentError::Busy(e)),
            Err(e) => Err(DocumentError::Failed(e)),
        }
    }

    fn import(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.import_expected(from, file, placing, naming, None, None)
    }

    fn import_checked(
        &self,
        from: &Path,
        file: &str,
        document: &str,
        expected_revision: &str,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.import_expected(from, file, Placing::Replace(document), naming, Some(expected_revision), None)
    }

    fn import_checked_at(
        &self,
        from: &Path,
        file: &str,
        document: &str,
        expected_revision: &str,
        expected_stack: Option<&str>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.import_expected(
            from,
            file,
            Placing::Replace(document),
            naming,
            Some(expected_revision),
            Some(expected_stack),
        )
    }
}

impl AppDocuments<'_> {
    fn import_expected(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
        expected_revision: Option<&str>,
        expected_stack: Option<Option<&str>>,
    ) -> Result<DocumentEntry, DocumentError> {
        let store = self.store().ok_or_else(|| DocumentError::Unsupported("the gallery wasn't read yet".into()))?;
        let ext = Path::new(file).extension().map(|x| x.to_string_lossy().to_lowercase());
        if !ext.is_some_and(|x| BROUGHT_EXTENSIONS.contains(&x.as_str())) {
            return Err(DocumentError::Unsupported(format!("{file} isn't an artwork's file")));
        }
        let root = PathBuf::from(store.root());
        let local = |id: &str| {
            folders::find_artwork(&root, id).ok_or_else(|| DocumentError::NotFound(format!("no artwork `{id}`")))
        };
        // the artwork replaced, with what it holds as the package starts being read
        let (into, old) = match placing {
            Placing::New => (root.clone(), None),
            Placing::Beside(id) => (local(id)?.parent().map_or_else(|| root.clone(), Path::to_path_buf), None),
            Placing::Replace(id) => {
                let old = if expected_revision.is_some() { checked_original(&root, id)? } else { local(id)? };
                // an open one is never brought in over
                let (held, original_receipt) = folders::unless_in_use(&old, || {
                    if let Some(expected) = expected_stack {
                        let current = checked_original(&root, id)?;
                        if current != old || !matches_checked_parent(&root, &current, expected) {
                            return Err(original_moved());
                        }
                    }
                    // Do not use a more recent baseline than the revision the plugin actually
                    // observed and chose to replace. Keep the legacy path unchanged.
                    let revision = revision_of(&old)
                        // i18n: literal — plugin protocol diagnostic for its author
                        .ok_or_else(|| DocumentError::NotFound("it isn't saved yet".into()))?;
                    if expected_revision.is_some_and(|expected| revision != expected) {
                        // i18n: literal — plugin protocol diagnostic for its author
                        return Err(DocumentError::Busy("it no longer matches the expected closed revision".into()));
                    }
                    let receipt = if expected_revision.is_some() {
                        // The old stamp-based format has no current saved identity receipt. A
                        // unique legacy artwork can be kept beside instead of being retired.
                        if revision.contains(':') {
                            // i18n: literal — plugin protocol diagnostic for its author.
                            return Err(DocumentError::Busy("the original has only a legacy saved revision".into()));
                        }
                        if checked_original(&root, id)? != old {
                            if expected_stack.is_some() {
                                return Err(original_moved());
                            }
                            // i18n: literal — plugin protocol diagnostic for its author.
                            let why = "the original artwork's Gallery location changed";
                            return Err(DocumentError::Failed(why.into()));
                        }
                        let receipt = store
                            .capture_import_publication(&old)
                            .filter(|r| r.matches_revision(&revision) && r.still_expected(&store))
                            .ok_or_else(|| {
                                // i18n: literal — plugin protocol diagnostic for its author.
                                let why = "the original artwork's saved identity could not be confirmed";
                                DocumentError::Failed(why.into())
                            })?;
                        Some(receipt)
                    } else {
                        None
                    };
                    Ok((revision, receipt))
                })
                .ok_or_else(in_use)??;
                (old.parent().map_or_else(|| root.clone(), Path::to_path_buf), Some((old, held, original_receipt)))
            }
        };
        let (new, publication) =
            folders::bring_package_named(&store, from, &into, naming).map_err(DocumentError::Failed)?;
        #[cfg(test)]
        brought_hook::brought(&new);
        match (&old, placing) {
            (Some((old, held, original_receipt)), _) => {
                // (nor one opened while the package was read, which takes seconds with a big one, or
                // painted on and shut again meanwhile)
                if folders::put_over_if(&store, old, &new, || {
                    publication.as_ref().is_some_and(|p| p.still_expected(&store))
                        && revision_of(old).as_ref() == Some(held)
                        && original_receipt.as_ref().is_none_or(|r| {
                            r.still_expected(&store)
                                && checked_original(&root, &folder_name(old))
                                    .is_ok_and(|path| path.as_path() == old.as_path())
                        })
                })
                .is_none()
                {
                    // bring_package_named has already published this artwork. Another Gallery or
                    // editor may own it now, even if it was closed again. Refusal is not authority
                    // to remove it, or to remove whatever now occupies that path.
                    self.folders.note_brought(|b| b.copies += 1);
                    return Err(retained(
                        &new,
                        // i18n: literal — plugin protocol diagnostic for its author
                        "replacement refused: the original or incoming artwork changed, is open, or its Gallery place could not be updated",
                    ));
                }
                self.folders.note_brought(|b| b.updated += 1);
            }
            (None, Placing::Beside(_)) => self.folders.note_brought(|b| b.copies += 1),
            (None, _) => self.folders.note_brought(|b| b.added += 1),
        }
        #[cfg(test)]
        brought_hook::before_receipt(&new);
        let unconfirmed = || {
            // i18n: literal — plugin protocol diagnostic for its author
            retained(&new, "the imported artwork's current Gallery owner or saved revision could not be confirmed")
        };
        let publication = publication.as_ref().filter(|p| p.published(&store)).ok_or_else(unconfirmed)?;
        // The actual saved folder, not a requested stack that may have vanished during import.
        let stack = new.parent().filter(|parent| *parent != root.as_path());
        // Another valid artwork can occupy the old path, even with the same revision counter.
        // Do not return it as the imported document. The recorded Gallery counts remain truthful.
        let placed = entry(&new, stack).ok_or_else(unconfirmed)?;
        (publication.matches_revision(&placed.revision) && publication.published(&store))
            .then_some(placed)
            .ok_or_else(unconfirmed)
    }
}

/// Deterministic test boundaries after an artwork was published: before replacement placement
/// and before the final receipt is read.
#[cfg(test)]
pub(crate) mod brought_hook {
    use std::cell::RefCell;
    use std::path::Path;

    type Hook = Box<dyn FnOnce(&Path)>;

    thread_local! {
        static BROUGHT: RefCell<Option<Hook>> = const { RefCell::new(None) };
        static BEFORE_RECEIPT: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// What runs, once, on this thread.
    pub(crate) fn on_brought(hook: Hook) {
        BROUGHT.set(Some(hook));
    }

    pub(crate) fn brought(dir: &Path) {
        if let Some(hook) = BROUGHT.take() {
            hook(dir);
        }
    }

    pub(crate) fn on_before_receipt(hook: Hook) {
        BEFORE_RECEIPT.set(Some(hook));
    }

    pub(crate) fn before_receipt(dir: &Path) {
        if let Some(hook) = BEFORE_RECEIPT.take() {
            hook(dir);
        }
    }
}
