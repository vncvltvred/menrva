//! The app's documents (its artworks, its projects: [`crate::format::App::calling_documents`]) as a
//! plugin reaches them: listed as the gallery has them (`gallery.list`), one written out as the
//! app's own file, the file Share makes (`document.export`), and a file brought in as a document
//! (`gallery.import`): new, beside another, or in another's place.
//!
//! Files go to and come from the plugin's own folder or one of its granted folders
//! ([`crate::folders::Place`]) without passing through its memory; or, small enough, as base64.
//!
//! - [`DocumentAccess`]: the app's side, over its own documents.
//! - [`call`]: the methods, answered through it.

use std::path::Path;

use serde_json::{Value, json};

use crate::app::{Answer, ApiError};
use crate::folders::{FolderCall, Place, passing};
use crate::import_staging::PrivatePassing;

/// The most bytes of a document handed over as base64 (`document.export` without `to`, and
/// `gallery.import` with `data`): past it, a file goes through a folder.
pub const MOST_DATA: usize = 32 << 20;

/// A document, as the gallery has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentEntry {
    /// The app's id for it: the same while it is there, never another's.
    pub document: String,
    pub name: String,
    /// What Share names its file, without the extension.
    pub file_name: String,
    /// Its file's extension, as Share names it.
    pub extension: String,
    /// What it holds, as text: another whenever what it holds changes, and only then (one opened
    /// and left as it was keeps it). Compared, never read.
    pub revision: String,
    /// Whether it is open now.
    pub open: bool,
    /// The stack (a folder of documents) it is in, by the app's id for it; none at the top.
    pub stack: Option<String>,
    /// When it was last changed, milliseconds since 1970.
    pub modified_ms: i64,
}

impl DocumentEntry {
    pub fn to_json(&self) -> Value {
        json!({
            "document": self.document,
            "name": self.name,
            "file_name": self.file_name,
            "extension": self.extension,
            "revision": self.revision,
            "open": self.open,
            "stack": self.stack,
            "modified": self.modified_ms,
        })
    }
}

/// A document written out: what it held as it was written (its revision, read before), and the
/// extension Share gives such a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub revision: String,
    pub extension: String,
}

/// Where a document brought in goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placing<'a> {
    /// At the top of the gallery, as a new one.
    New,
    /// Beside document `id`, in its stack.
    Beside(&'a str),
    /// In document `id`'s place, which goes (refused while it is open, or if it changed as the file
    /// was read). If the incoming document was already published before refusal, it is not removed.
    Replace(&'a str),
}

/// What a document brought in is named: as it came, `name`, or as it came with `suffix` after it
/// in brackets (`Cat (from folder)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming<'a> {
    AsItCame,
    Named(&'a str),
    Suffixed(&'a str),
}

/// Why the app couldn't do something with a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentError {
    /// No such document (or none open, where one was meant).
    NotFound(String),
    /// Not now: something under way on it, or it is open. Try again before long.
    Busy(String),
    /// The incoming document was published, but the placement or final Gallery receipt could
    /// not be confirmed. Review Gallery before trying again; do not automatically import another.
    Retained(String),
    /// Something this app can't do (a format it doesn't write, a file it doesn't read).
    Unsupported(String),
    /// Anything else (a file that doesn't read, no room): nothing was changed.
    Failed(String),
}

impl DocumentError {
    pub fn to_api(&self) -> ApiError {
        match self {
            DocumentError::NotFound(why) => ApiError::not_found(why.clone()),
            DocumentError::Busy(why) => ApiError::new("busy", why.clone()),
            DocumentError::Retained(why) => ApiError::new("retained", why.clone()),
            DocumentError::Unsupported(why) => ApiError::unsupported(why.clone()),
            DocumentError::Failed(why) => ApiError::refused(why.clone()),
        }
    }
}

/// The app's documents, as a plugin reaches them. Each call may take a while (a document opened to
/// be written out): the host doesn't count it against the plugin's time.
pub trait DocumentAccess {
    /// Every document, the stacks' too, in the gallery's order.
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError>;
    /// Document `document` (none: the one open) written to the local file `to` as `format`
    /// (`document`: the app's own file, as Share makes it).
    fn export(&self, document: Option<&str>, format: &str, to: &Path) -> Result<Exported, DocumentError>;
    /// The local file `from` (named `file`, by which its kind is told) brought in as a document,
    /// `placing` it and `naming` it so: the new document, as the gallery has it now.
    fn import(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError>;

    /// Replace only the previously observed revision of `document`. Implementations must
    /// compare it when admitting the actual original, not obtain a new replacement baseline.
    /// Older adapters may refuse this optional capability, never silently replace unchecked.
    fn import_checked(
        &self,
        _from: &Path,
        _file: &str,
        _document: &str,
        _expected_revision: &str,
        _naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        // i18n: literal — optional plugin protocol capability.
        Err(DocumentError::Unsupported("checked document replacement unavailable".into()))
    }

    /// Like checked replacement, also bound to the previously listed direct Gallery parent.
    /// None means the root Gallery, not "ignore the parent". An old adapter must refuse rather
    /// than silently reduce this to checked revision-only replacement.
    fn import_checked_at(
        &self,
        _from: &Path,
        _file: &str,
        _document: &str,
        _expected_revision: &str,
        _expected_stack: Option<&str>,
        _naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        // i18n: literal — optional plugin protocol capability.
        Err(DocumentError::Unsupported("location-bound document replacement unavailable".into()))
    }
}

/// The formats `document.export` writes.
pub const FORMATS: [&str; 1] = ["document"];

fn opt_text<'v>(args: &'v Value, key: &str) -> Result<Option<&'v str>, ApiError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(ApiError::bad(format!("`{key}` is text"))),
    }
}

/// A None stack constraint is an older revision-only request; Some(None) explicitly binds
/// the root Gallery, and Some(Some(id)) explicitly binds that direct stack.
#[derive(Clone, Copy)]
struct CheckedReplacement<'a> {
    document: &'a str,
    revision: &'a str,
    stack: Option<Option<&'a str>>,
}

fn import_source(
    access: &dyn DocumentAccess,
    path: &Path,
    file: &str,
    placing: Placing<'_>,
    naming: Naming<'_>,
    checked: Option<CheckedReplacement<'_>>,
) -> Result<DocumentEntry, ApiError> {
    match checked {
        Some(CheckedReplacement { document, revision, stack: Some(parent) }) => {
            access.import_checked_at(path, file, document, revision, parent, naming)
        }
        Some(CheckedReplacement { document, revision, stack: None }) => {
            access.import_checked(path, file, document, revision, naming)
        }
        None => access.import(path, file, placing, naming),
    }
    .map_err(|e| e.to_api())
}

/// Recheck an admitted source before the path-based app import and again before returning any
/// association or source receipt. After a successful import, a changed source is not a fresh
/// failed import: the app has already published an artwork. The future durable protocol still
/// needs an independently verified publication/intent, not just this transient source receipt.
fn import_staged(
    access: &dyn DocumentAccess,
    stage: &PrivatePassing,
    file: &str,
    placing: Placing<'_>,
    naming: Naming<'_>,
    checked: Option<CheckedReplacement<'_>>,
) -> Result<DocumentEntry, ApiError> {
    stage.verify().map_err(|e| ApiError::refused(e.to_string()))?;
    let entry = import_source(access, stage.path(), file, placing, naming, checked)?;
    if stage.verify().is_err() {
        return Err(DocumentError::Retained(format!(
            // i18n: literal — plugin protocol diagnostic for its author
            "the private import source changed after document `{}` was published. Review Gallery before retrying",
            entry.document,
        ))
        .to_api());
    }
    Ok(entry)
}

/// `document.export { document?, format?, to? }`, `gallery.list { document? }` and
/// `gallery.import { path, folder? | data, file, replace? | beside?, name? | suffix? }`.
/// `gallery.import_checked` requires `replace` and `expected_revision`. The location-bound
/// `gallery.import_checked_at` additionally requires `expected_stack` (explicit null for root).
/// All answers reach the app's `access` (none: no documents available) and folders `at`.
pub fn call(method: &str, args: &Value, access: Option<&dyn DocumentAccess>, at: &FolderCall<'_>) -> Answer {
    let access = access.ok_or_else(|| ApiError::unsupported("this app's documents can't be reached by plugins"))?;
    match method {
        "gallery.list" => {
            let only = opt_text(args, "document")?;
            let listed = access.list().map_err(|e| e.to_api())?;
            Ok(Value::Array(
                listed.iter().filter(|d| only.is_none_or(|id| d.document == id)).map(DocumentEntry::to_json).collect(),
            ))
        }
        "document.export" => {
            let document = opt_text(args, "document")?;
            let format = opt_text(args, "format")?.unwrap_or("document");
            if !FORMATS.contains(&format) {
                return Err(ApiError::unsupported(format!("this app doesn't write `{format}`")));
            }
            let to = args.get("to").filter(|t| !t.is_null()).map(|t| Place::of(t, at)).transpose()?;
            let file = passing(at.scratch)?;
            let exported = access.export(document, format, file.path()).map_err(|e| e.to_api())?;
            // For a granted folder remember the exact bytes exported, before writing them.
            let fingerprint = if matches!(&to, Some(Place::Folder { .. })) {
                Some(crate::digest::file_sha256(file.path()).map_err(|e| ApiError::refused(e.to_string()))?)
            } else {
                None
            };
            let mut answer = match to {
                Some(to) => to.write_from(file.path(), at.storage)?,
                None => {
                    let bytes = std::fs::read(file.path()).map_err(|e| ApiError::refused(e.to_string()))?;
                    if bytes.len() > MOST_DATA {
                        return Err(ApiError::new("too_big", "the file is too big to hand over: give `to`"));
                    }
                    json!({ "data": crate::text::base64_encode(&bytes), "size": bytes.len() })
                }
            };
            if let Some(fields) = answer.as_object_mut() {
                fields.insert("revision".into(), json!(exported.revision));
                fields.insert("extension".into(), json!(exported.extension));
                if let Some((size, sha256)) = fingerprint
                    && fields.get("size").and_then(Value::as_u64) == Some(size)
                {
                    fields.insert("sha256".into(), json!(sha256));
                }
            }
            Ok(answer)
        }
        "gallery.import" | "gallery.import_checked" | "gallery.import_checked_at" => {
            let placing = match (opt_text(args, "replace")?, opt_text(args, "beside")?) {
                (Some(_), Some(_)) => return Err(ApiError::bad("`replace` or `beside`, not both")),
                (Some(id), None) => Placing::Replace(id),
                (None, Some(id)) => Placing::Beside(id),
                (None, None) => Placing::New,
            };
            // A separate method is intentional: an older host rejects it rather than silently
            // ignoring an added argument and replacing a newer artwork.
            let checked = if matches!(method, "gallery.import_checked" | "gallery.import_checked_at") {
                let Placing::Replace(id) = placing else {
                    // i18n: literal — plugin protocol argument.
                    return Err(ApiError::bad("`replace` is required for checked import"));
                };
                let expected = opt_text(args, "expected_revision")?
                    .filter(|r| !r.is_empty())
                    // i18n: literal — plugin protocol argument.
                    .ok_or_else(|| ApiError::bad("`expected_revision` is required for checked import"))?;
                let stack = if method == "gallery.import_checked_at" {
                    Some(match args.get("expected_stack") {
                        Some(Value::Null) => None,
                        Some(Value::String(id)) if !id.is_empty() => Some(id.as_str()),
                        _ => {
                            // i18n: literal — plugin protocol argument.
                            return Err(ApiError::bad("`expected_stack` must be explicit null or a nonempty stack ID"));
                        }
                    })
                } else {
                    None
                };
                Some(CheckedReplacement { document: id, revision: expected, stack })
            } else {
                None
            };
            let naming = match (opt_text(args, "name")?, opt_text(args, "suffix")?) {
                (Some(_), Some(_)) => return Err(ApiError::bad("`name` or `suffix`, not both")),
                (Some(name), None) => Naming::Named(name),
                (None, Some(suffix)) => Naming::Suffixed(suffix),
                (None, None) => Naming::AsItCame,
            };
            // Before and after a potentially slow provider read; checked callers also bind the
            // earlier revision in the app's actual import admission, not just this host listing.
            let held = || -> Result<Option<String>, ApiError> {
                let Placing::Replace(id) = placing else { return Ok(None) };
                let listed = access.list().map_err(|e| e.to_api())?;
                let mut matching = listed.into_iter().filter(|d| d.document == id);
                let found = matching.next();
                if let Some(checked) = checked {
                    if matching.next().is_some() {
                        // i18n: literal — duplicate IDs do not authorize a replacement or retry.
                        return Err(ApiError::refused("the document ID is ambiguous in the gallery"));
                    }
                    // i18n: literal — plugin protocol diagnostic.
                    let document = found.as_ref().ok_or_else(|| ApiError::not_found(format!("no document `{id}`")))?;
                    if document.open || document.revision != checked.revision {
                        // i18n: literal — optional plugin protocol capability.
                        let why = "it no longer matches the expected closed revision";
                        return Err(DocumentError::Busy(why.into()).to_api());
                    }
                    if checked.stack.is_some_and(|stack| document.stack.as_deref() != stack) {
                        // i18n: literal — plugin protocol diagnostic.
                        let why = "it moved from the expected Gallery location";
                        return Err(DocumentError::Busy(why.into()).to_api());
                    }
                }
                Ok(found.map(|d| d.revision))
            };
            let mut fingerprint = None;
            let entry = match opt_text(args, "data")? {
                Some(data) => {
                    if checked.is_some() {
                        let _ = held()?;
                    }
                    let file = opt_text(args, "file")?.ok_or_else(|| ApiError::bad("`file` names what `data` is"))?;
                    let bytes = crate::text::base64_decode(data).ok_or_else(|| ApiError::bad("`data` isn't base64"))?;
                    if bytes.len() > MOST_DATA {
                        return Err(ApiError::new("too_big", "the file is too big to hand over: give `path`"));
                    }
                    let mut stage =
                        PrivatePassing::reserve(at.scratch).map_err(|e| ApiError::refused(e.to_string()))?;
                    stage.write_bytes(&bytes).map_err(|e| ApiError::refused(format!("no room for the file: {e}")))?;
                    import_staged(access, &stage, file, placing, naming, checked)?
                }
                None => {
                    let from = Place::of(args, at)?;
                    let before = held()?;
                    let (local, staged) = from.local_import(at.scratch)?;
                    if let Some(stage) = &staged {
                        fingerprint = Some(stage.fingerprint().map_err(|e| ApiError::refused(e.to_string()))?);
                    }
                    if held()? != before {
                        return Err(DocumentError::Busy("it changed as the file was read".into()).to_api());
                    }
                    from.ensure_current()?;
                    match &staged {
                        Some(stage) => import_staged(access, stage, &from.name(), placing, naming, checked)?,
                        None => import_source(access, &local, &from.name(), placing, naming, checked)?,
                    }
                }
            };
            let mut answer = entry.to_json();
            if let Some((size, sha256)) = fingerprint
                && let Some(fields) = answer.as_object_mut()
            {
                fields.insert("source_size".into(), json!(size));
                fields.insert("source_sha256".into(), json!(sha256));
            }
            Ok(answer)
        }
        _ => Err(ApiError::unknown_method(method)),
    }
}

#[cfg(test)]
mod tests;
