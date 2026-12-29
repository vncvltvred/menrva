//! A plugin reaching an app's documents: listed, written out into its folders or handed over, and
//! files brought in as documents, through a fake app of documents in memory.

use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::app::Storage;
use crate::folders::{FolderAccess, FolderEntry, FolderError, Grants, PlainFolderAccess};

struct Files;

impl Storage for Files {}

/// A document of the fake app: its id, name, what it holds, and whether it is open.
#[derive(Clone)]
struct Doc {
    id: String,
    name: String,
    bytes: Vec<u8>,
    open: bool,
    stack: Option<String>,
}

/// An app whose documents are bytes, named, in order; written out as `DOC:<name>:<bytes>`.
#[derive(Default)]
struct Fake {
    docs: Mutex<Vec<Doc>>,
    busy: Mutex<bool>,
}

impl Fake {
    fn with(docs: &[(&str, &str, &str)]) -> Fake {
        let docs = docs
            .iter()
            .map(|(id, name, bytes)| Doc {
                id: (*id).into(),
                name: (*name).into(),
                bytes: bytes.as_bytes().to_vec(),
                open: false,
                stack: None,
            })
            .collect();
        Fake { docs: Mutex::new(docs), busy: Mutex::new(false) }
    }

    fn entry(d: &Doc) -> DocumentEntry {
        DocumentEntry {
            document: d.id.clone(),
            name: d.name.clone(),
            file_name: d.name.replace(' ', "_"),
            extension: "doc".into(),
            revision: format!("{}", d.bytes.len() * 7 + d.bytes.first().copied().unwrap_or(0) as usize),
            open: d.open,
            stack: d.stack.clone(),
            modified_ms: 0,
        }
    }

    fn names(&self) -> Vec<String> {
        self.docs.lock().unwrap().iter().map(|d| d.name.clone()).collect()
    }
}

impl DocumentAccess for Fake {
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError> {
        Ok(self.docs.lock().unwrap().iter().map(Fake::entry).collect())
    }

    fn export(&self, document: Option<&str>, format: &str, to: &Path) -> Result<Exported, DocumentError> {
        assert_eq!(format, "document");
        if *self.busy.lock().unwrap() {
            return Err(DocumentError::Busy("a stroke is under way".into()));
        }
        let docs = self.docs.lock().unwrap();
        let doc = match document {
            Some(id) => docs.iter().find(|d| d.id == id),
            None => docs.iter().find(|d| d.open),
        };
        let doc = doc.ok_or_else(|| DocumentError::NotFound("no such document".into()))?;
        let mut bytes = format!("DOC:{}:", doc.name).into_bytes();
        bytes.extend_from_slice(&doc.bytes);
        std::fs::write(to, bytes).map_err(|e| DocumentError::Failed(e.to_string()))?;
        Ok(Exported { revision: Fake::entry(doc).revision, extension: "doc".into() })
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

impl Fake {
    fn import_expected(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
        expected: Option<&str>,
        expected_stack: Option<Option<&str>>,
    ) -> Result<DocumentEntry, DocumentError> {
        if !file.ends_with(".doc") {
            return Err(DocumentError::Unsupported(format!("{file} is no document")));
        }
        let read = std::fs::read(from).map_err(|e| DocumentError::Failed(e.to_string()))?;
        let text = String::from_utf8(read).map_err(|_| DocumentError::Failed("damaged".into()))?;
        let rest = text.strip_prefix("DOC:").ok_or_else(|| DocumentError::Failed("damaged".into()))?;
        let (came, bytes) = rest.split_once(':').ok_or_else(|| DocumentError::Failed("damaged".into()))?;
        let name = match naming {
            Naming::AsItCame => came.to_owned(),
            Naming::Named(name) => name.to_owned(),
            Naming::Suffixed(suffix) => format!("{came} ({suffix})"),
        };
        let mut docs = self.docs.lock().unwrap();
        let id = format!("d{}", docs.len() + 100);
        let mut doc = Doc { id, name, bytes: bytes.as_bytes().to_vec(), open: false, stack: None };
        match placing {
            Placing::New => docs.push(doc.clone()),
            Placing::Beside(other) => {
                let at = docs.iter().position(|d| d.id == other).ok_or(DocumentError::NotFound(other.into()))?;
                doc.stack.clone_from(&docs[at].stack);
                docs.insert(at + 1, doc.clone());
            }
            Placing::Replace(other) => {
                let at = docs.iter().position(|d| d.id == other).ok_or(DocumentError::NotFound(other.into()))?;
                if docs[at].open
                    || expected.is_some_and(|r| Fake::entry(&docs[at]).revision != r)
                    || expected_stack.is_some_and(|stack| docs[at].stack.as_deref() != stack)
                {
                    // i18n: literal — synthetic adapter diagnostic.
                    return Err(DocumentError::Busy("the observed closed revision changed".into()));
                }
                doc.stack.clone_from(&docs[at].stack);
                docs[at] = doc.clone();
            }
        }
        Ok(Fake::entry(&doc))
    }
}

/// The documents, the first written on (saved, and shut again) between one look at them and the next.
struct WrittenOn(Fake);

impl DocumentAccess for WrittenOn {
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError> {
        let listed = self.0.list();
        self.0.docs.lock().unwrap()[0].bytes.push(b'!');
        listed
    }

    fn export(&self, document: Option<&str>, format: &str, to: &Path) -> Result<Exported, DocumentError> {
        self.0.export(document, format, to)
    }

    fn import(
        &self,
        from: &Path,
        file: &str,
        to: Placing<'_>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.0.import(from, file, to, naming)
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("craft-documents-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A plugin's folders: its own `data/`, and one granted folder (`f1`).
struct Folders {
    store: PathBuf,
    folder: PathBuf,
    grants: Grants,
}

impl Folders {
    fn new(name: &str) -> Folders {
        let (store, folder) = (dir(&format!("{name}-store")), dir(&format!("{name}-folder")));
        let mut grants = Grants::default();
        assert_eq!(grants.grant(&folder.to_string_lossy(), "Sync").as_deref(), Some("f1"));
        Folders { store, folder, grants }
    }

    fn data(&self) -> PathBuf {
        self.store.join("data")
    }

    fn scratch(&self) -> PathBuf {
        self.store.join("scratch")
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.store);
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

macro_rules! at {
    ($f:expr, $data:ident, $scratch:ident) => {
        FolderCall {
            grants: &$f.grants,
            access: Some(&PlainFolderAccess),
            scratch: &$scratch,
            data: Some($data.as_path()),
            storage: &Files,
        }
    };
}

#[test]
fn checked_gallery_import_refuses_the_stale_caller_revision_before_reading() {
    let f = Folders::new("checked-stale");
    let scratch = f.scratch();
    std::fs::write(f.folder.join("Source.doc"), IMPORT_SOURCE).unwrap();
    let provider = StagedProvider::new(scratch.clone(), ReadStage::Complete);
    let at = FolderCall { grants: &f.grants, access: Some(&provider), scratch: &scratch, data: None, storage: &Files };
    // i18n: literal — synthetic artwork.
    let app = Fake::with(&[("a1", "Original", "old")]);
    let observed = app.list().unwrap()[0].revision.clone();
    app.docs.lock().unwrap()[0].bytes.extend_from_slice(b" edited");
    let expected = app.list().unwrap()[0].revision.clone();
    let folder = json!({"folder":"f1", "path":"Source.doc", "replace":"a1", "expected_revision":observed});
    let base64 = json!({
        "data":crate::text::base64_encode(IMPORT_SOURCE), "file":"Source.doc", "replace":"a1", "expected_revision":observed
    });
    for args in [&folder, &base64] {
        assert_eq!(call("gallery.import_checked", args, Some(&app), &at).map_err(|e| e.code), Err("busy"));
        assert!(provider.target.lock().unwrap().is_none());
        assert!(!scratch.exists(), "a stale checked request should not stage a source");
        assert_eq!(app.docs.lock().unwrap()[0].bytes, b"old edited");
    }
    for args in [
        json!({"folder":"f1", "path":"Source.doc", "replace":"a1"}),
        json!({"folder":"f1", "path":"Source.doc", "replace":"a1", "expected_revision":""}),
        json!({"folder":"f1", "path":"Source.doc", "replace":"a1", "expected_revision":7}),
        json!({"folder":"f1", "path":"Source.doc", "beside":"a1", "expected_revision":expected}),
        json!({"folder":"f1", "path":"Source.doc", "expected_revision":expected}),
    ] {
        assert_eq!(call("gallery.import_checked", &args, Some(&app), &at).map_err(|e| e.code), Err("bad_arguments"));
    }
    assert!(provider.target.lock().unwrap().is_none());
    let mut current = folder.clone();
    current["expected_revision"] = json!(expected);
    let entry = call("gallery.import_checked", &current, Some(&app), &at).unwrap();
    assert_eq!(entry["source_sha256"], crate::digest::sha256(IMPORT_SOURCE));
    assert_eq!(entry["source_size"].as_u64(), Some(IMPORT_SOURCE.len() as u64));
    assert_eq!(app.docs.lock().unwrap()[0].bytes, b"tweet");
    assert_eq!(app.docs.lock().unwrap().len(), 1);
    // Legacy callers still replace the baseline they observe at call time, not the earlier
    // snapshot (and their existing argument semantics have not changed).
    // i18n: literal — synthetic artwork.
    let legacy = Fake::with(&[("a1", "Original", "old edited")]);
    let mut old = folder;
    old.as_object_mut().unwrap().remove("expected_revision");
    assert!(call("gallery.import", &old, Some(&legacy), &at).is_ok());
    assert_eq!(legacy.docs.lock().unwrap()[0].bytes, b"tweet");
}

#[test]
fn checked_gallery_import_refuses_equal_revision_duplicate_ids_without_reading() {
    let f = Folders::new("checked-ambiguous");
    let scratch = f.scratch();
    let provider = StagedProvider::new(scratch.clone(), ReadStage::Complete);
    let at = FolderCall { grants: &f.grants, access: Some(&provider), scratch: &scratch, data: None, storage: &Files };
    // i18n: literal — synthetic artwork.
    let app = Fake::with(&[("a1", "Original", "same1"), ("a1", "Other", "same2")]);
    app.docs.lock().unwrap()[1].stack = Some("stack".into());
    let listed = app.list().unwrap();
    assert_eq!(listed[0].revision, listed[1].revision);
    let args = json!({
        "folder":"f1", "path":"Source.doc", "replace":"a1", "expected_revision":listed[0].revision
    });
    assert_eq!(call("gallery.import_checked", &args, Some(&app), &at).map_err(|e| e.code), Err("refused"));
    assert!(provider.target.lock().unwrap().is_none());
    assert!(!scratch.exists());
    assert_eq!(app.docs.lock().unwrap()[0].bytes, b"same1");
    assert_eq!(app.docs.lock().unwrap()[1].bytes, b"same2");
}

/// The host's last listing is still valid, but a new edit is admitted just before the adapter
/// gets the actual original. Only the checked adapter may decide whether that revision is safe.
struct ChangedAtAdmission {
    app: Fake,
    checked: Mutex<u32>,
}

impl DocumentAccess for ChangedAtAdmission {
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError> {
        self.app.list()
    }

    fn export(&self, document: Option<&str>, format: &str, to: &Path) -> Result<Exported, DocumentError> {
        self.app.export(document, format, to)
    }

    fn import(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.app.import(from, file, placing, naming)
    }

    fn import_checked(
        &self,
        from: &Path,
        file: &str,
        document: &str,
        expected_revision: &str,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        *self.checked.lock().unwrap() += 1;
        self.app.docs.lock().unwrap()[0].bytes.extend_from_slice(b" edited");
        self.app.import_checked(from, file, document, expected_revision, naming)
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
        *self.checked.lock().unwrap() += 1;
        let mut docs = self.app.docs.lock().unwrap();
        docs[0].stack = if docs[0].stack.is_none() { Some("new-parent".into()) } else { None };
        drop(docs);
        self.app.import_checked_at(from, file, document, expected_revision, expected_stack, naming)
    }
}

#[test]
fn checked_gallery_import_passes_the_observed_revision_to_actual_admission() {
    let f = Folders::new("checked-handoff");
    let (data, scratch) = (f.data(), f.scratch());
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(f.folder.join("Source.doc"), IMPORT_SOURCE).unwrap();
    std::fs::write(data.join("Source.doc"), IMPORT_SOURCE).unwrap();
    let at = at!(f, data, scratch);
    for args in [
        json!({"folder": "f1", "path": "Source.doc"}),
        json!({"path": "Source.doc"}),
        json!({"data": crate::text::base64_encode(IMPORT_SOURCE), "file": "Source.doc"}),
    ] {
        // i18n: literal — synthetic artwork.
        let app = ChangedAtAdmission { app: Fake::with(&[("a1", "Original", "old")]), checked: Mutex::new(0) };
        let expected = app.list().unwrap()[0].revision.clone();
        let mut args = args;
        args["replace"] = json!("a1");
        args["expected_revision"] = json!(expected);
        assert_eq!(call("gallery.import_checked", &args, Some(&app), &at).map_err(|e| e.code), Err("busy"));
        assert_eq!(*app.checked.lock().unwrap(), 1);
        assert_eq!(app.app.docs.lock().unwrap()[0].bytes, b"old edited");
        assert_eq!(app.app.docs.lock().unwrap().len(), 1);
    }
}

#[test]
fn location_checked_gallery_import_requires_the_observed_parent_even_with_equal_revision() {
    let f = Folders::new("checked-parent");
    let scratch = f.scratch();
    std::fs::write(f.folder.join("Source.doc"), IMPORT_SOURCE).unwrap();
    let provider = StagedProvider::new(scratch.clone(), ReadStage::Complete);
    let at = FolderCall { grants: &f.grants, access: Some(&provider), scratch: &scratch, data: None, storage: &Files };
    for (before, after) in [(None, Some("stack-b")), (Some("stack-a"), None), (Some("stack-a"), Some("stack-b"))] {
        // i18n: literal — synthetic artwork.
        let app = Fake::with(&[("a1", "Original", "old")]);
        app.docs.lock().unwrap()[0].stack = before.map(str::to_owned);
        let observed = app.list().unwrap()[0].clone();
        app.docs.lock().unwrap()[0].stack = after.map(str::to_owned);
        assert_eq!(app.list().unwrap()[0].revision, observed.revision);
        let args = json!({
            "folder":"f1", "path":"Source.doc", "replace":"a1",
            "expected_revision":observed.revision, "expected_stack":observed.stack
        });
        assert_eq!(call("gallery.import_checked_at", &args, Some(&app), &at).map_err(|e| e.code), Err("busy"));
        assert!(provider.target.lock().unwrap().is_none());
        assert!(!scratch.exists());
        assert_eq!(app.docs.lock().unwrap()[0].stack.as_deref(), after);
        assert_eq!(app.docs.lock().unwrap()[0].bytes, b"old");

        let mut no_parent = args.clone();
        no_parent.as_object_mut().unwrap().remove("expected_stack");
        assert_eq!(
            call("gallery.import_checked_at", &no_parent, Some(&app), &at).map_err(|e| e.code),
            Err("bad_arguments")
        );
        for invalid in [json!(""), json!(true), json!(1), json!([])] {
            let mut malformed = args.clone();
            malformed["expected_stack"] = invalid;
            assert_eq!(
                call("gallery.import_checked_at", &malformed, Some(&app), &at).map_err(|e| e.code),
                Err("bad_arguments")
            );
        }
        assert!(provider.target.lock().unwrap().is_none());

        // A now-current parent with the same original revision is admissible. Base64 doesn't
        // touch the provider; the earlier stale-folder refusals must remain read-free.
        let current = json!({
            "data":crate::text::base64_encode(IMPORT_SOURCE), "file":"Source.doc", "replace":"a1",
            "expected_revision":observed.revision, "expected_stack":after
        });
        let entry = call("gallery.import_checked_at", &current, Some(&app), &at).unwrap();
        assert_eq!(entry["stack"], json!(after));
        assert_eq!(app.docs.lock().unwrap()[0].bytes, b"tweet");
        assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);
        std::fs::remove_dir(&scratch).unwrap();

        // Existing revision-only checked callers retain their previous explicit capability.
        // i18n: literal — synthetic artwork.
        let legacy = Fake::with(&[("a1", "Original", "old")]);
        legacy.docs.lock().unwrap()[0].stack = after.map(str::to_owned);
        let mut old = current.clone();
        old.as_object_mut().unwrap().remove("expected_stack");
        assert!(call("gallery.import_checked", &old, Some(&legacy), &at).is_ok());
        assert_eq!(legacy.docs.lock().unwrap()[0].bytes, b"tweet");
        std::fs::remove_dir(&scratch).unwrap();
    }
}

#[test]
fn location_checked_gallery_import_hands_the_parent_to_actual_admission() {
    let f = Folders::new("checked-parent-handoff");
    let (data, scratch) = (f.data(), f.scratch());
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(f.folder.join("Source.doc"), IMPORT_SOURCE).unwrap();
    std::fs::write(data.join("Source.doc"), IMPORT_SOURCE).unwrap();
    let at = at!(f, data, scratch);
    for initial in [None, Some("stack-a")] {
        for args in [
            json!({"folder":"f1", "path":"Source.doc"}),
            json!({"path":"Source.doc"}),
            json!({"data":crate::text::base64_encode(IMPORT_SOURCE), "file":"Source.doc"}),
        ] {
            // i18n: literal — synthetic artwork.
            let app = ChangedAtAdmission { app: Fake::with(&[("a1", "Original", "old")]), checked: Mutex::new(0) };
            app.app.docs.lock().unwrap()[0].stack = initial.map(str::to_owned);
            let observed = app.list().unwrap()[0].clone();
            let mut args = args;
            args["replace"] = json!("a1");
            args["expected_revision"] = json!(observed.revision);
            args["expected_stack"] = json!(observed.stack);
            assert_eq!(call("gallery.import_checked_at", &args, Some(&app), &at).map_err(|e| e.code), Err("busy"));
            assert_eq!(*app.checked.lock().unwrap(), 1);
            let docs = app.app.docs.lock().unwrap();
            assert_eq!(docs.len(), 1);
            assert_ne!(docs[0].stack.as_deref(), initial);
            assert_eq!(Fake::entry(&docs[0]).revision, observed.revision);
            assert_eq!(docs[0].bytes, b"old");
        }
    }
}

/// An adapter with R111's revision check, but no R113 parent-aware capability.
struct RevisionOnly(Fake);

impl DocumentAccess for RevisionOnly {
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError> {
        self.0.list()
    }

    fn export(&self, document: Option<&str>, format: &str, to: &Path) -> Result<Exported, DocumentError> {
        self.0.export(document, format, to)
    }

    fn import(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.0.import(from, file, placing, naming)
    }

    fn import_checked(
        &self,
        from: &Path,
        file: &str,
        document: &str,
        expected_revision: &str,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.0.import_checked(from, file, document, expected_revision, naming)
    }
}

#[test]
fn location_checked_gallery_import_never_downgrades_to_a_revision_only_adapter() {
    let f = Folders::new("checked-parent-unaware");
    let (data, scratch) = (f.data(), f.scratch());
    let at = at!(f, data, scratch);
    // i18n: literal — synthetic artwork.
    let app = RevisionOnly(Fake::with(&[("a1", "Original", "old")]));
    let observed = app.list().unwrap()[0].clone();
    let mut args = json!({
        "data":crate::text::base64_encode(IMPORT_SOURCE), "file":"Source.doc", "replace":"a1",
        "expected_revision":observed.revision, "expected_stack":observed.stack
    });
    assert_eq!(call("gallery.import_checked_at", &args, Some(&app), &at).map_err(|e| e.code), Err("unsupported"));
    assert_eq!(app.0.docs.lock().unwrap()[0].bytes, b"old");
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);
    args.as_object_mut().unwrap().remove("expected_stack");
    assert!(call("gallery.import_checked", &args, Some(&app), &at).is_ok());
    assert_eq!(app.0.docs.lock().unwrap()[0].bytes, b"tweet");
}

#[test]
fn checked_gallery_import_never_delegates_to_an_unaware_adapter_unchecked() {
    let f = Folders::new("checked-unaware");
    let (data, scratch) = (f.data(), f.scratch());
    let at = at!(f, data, scratch);
    // WrittenOn implements the old adapter contract only; the new method's default is refusal.
    // i18n: literal — synthetic artwork.
    let app = WrittenOn(Fake::with(&[("a1", "Original", "old")]));
    let revision = app.0.list().unwrap()[0].revision.clone();
    let args = json!({
        "data":crate::text::base64_encode(IMPORT_SOURCE), "file":"Source.doc", "replace":"a1", "expected_revision":revision
    });
    assert_eq!(call("gallery.import_checked", &args, Some(&app), &at).map_err(|e| e.code), Err("unsupported"));
    assert_eq!(app.0.docs.lock().unwrap()[0].bytes, b"old!");
    assert_eq!(app.0.docs.lock().unwrap().len(), 1);
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);
}

#[test]
fn documents_are_listed_as_the_gallery_has_them_one_or_all() {
    let app = Fake::with(&[("a1", "Cat", "meow"), ("a2", "Dog walk", "woof")]);
    let f = Folders::new("list");
    let (data, scratch) = (f.data(), f.scratch());
    let at = at!(f, data, scratch);
    let all = call("gallery.list", &json!({}), Some(&app), &at).unwrap();
    assert_eq!(all.as_array().map(Vec::len), Some(2));
    assert_eq!(
        all[1],
        json!({ "document": "a2", "name": "Dog walk", "file_name": "Dog_walk", "extension": "doc",
                "revision": "147", "open": false, "stack": null, "modified": 0 })
    );
    let one = call("gallery.list", &json!({ "document": "a1" }), Some(&app), &at).unwrap();
    assert_eq!(one.as_array().map(|a| a[0]["name"].clone()), Some(json!("Cat")));
    assert_eq!(call("gallery.list", &json!({ "document": "zz" }), Some(&app), &at), Ok(json!([])));
    assert_eq!(
        call("gallery.list", &json!({ "document": 3 }), Some(&app), &at).map_err(|e| e.code),
        Err("bad_arguments")
    );
    // an app with no documents to reach
    assert_eq!(call("gallery.list", &json!({}), None, &at).map_err(|e| e.code), Err("unsupported"));
}

#[test]
fn a_document_is_written_into_a_granted_folder_or_its_own_or_handed_over() {
    let app = Fake::with(&[("a1", "Cat", "meow")]);
    let f = Folders::new("export");
    let (data, scratch) = (f.data(), f.scratch());
    let at = at!(f, data, scratch);
    // straight into the folder, never through the plugin
    let args = json!({ "document": "a1", "to": { "folder": "f1", "path": "Cat.doc" } });
    let written = call("document.export", &args, Some(&app), &at).unwrap();
    assert_eq!(written["name"], "Cat.doc");
    assert_eq!((written["revision"].as_str(), written["extension"].as_str()), (Some("137"), Some("doc")));
    assert_eq!(written["size"], 12);
    assert_eq!(written["sha256"], crate::digest::sha256(b"DOC:Cat:meow"));
    assert_eq!(std::fs::read(f.folder.join("Cat.doc")).unwrap(), b"DOC:Cat:meow");
    // into its own folder
    let args = json!({ "document": "a1", "to": { "path": "out/Cat.doc" } });
    assert_eq!(call("document.export", &args, Some(&app), &at).unwrap()["size"], 12);
    assert_eq!(std::fs::read(data.join("out").join("Cat.doc")).unwrap(), b"DOC:Cat:meow");
    // handed over
    let handed = call("document.export", &json!({ "document": "a1" }), Some(&app), &at).unwrap();
    assert_eq!(handed["data"].as_str().and_then(crate::text::base64_decode), Some(b"DOC:Cat:meow".to_vec()));
    // none open, none such, a format it doesn't write, busy
    assert_eq!(call("document.export", &json!({}), Some(&app), &at).map_err(|e| e.code), Err("not_found"));
    let none = json!({ "document": "zz" });
    assert_eq!(call("document.export", &none, Some(&app), &at).map_err(|e| e.code), Err("not_found"));
    let png = json!({ "document": "a1", "format": "png" });
    assert_eq!(call("document.export", &png, Some(&app), &at).map_err(|e| e.code), Err("unsupported"));
    *app.busy.lock().unwrap() = true;
    let busy = call(
        "document.export",
        &json!({ "document": "a1", "to": { "folder": "f1", "path": "B.doc" } }),
        Some(&app),
        &at,
    );
    assert_eq!(busy.map_err(|e| e.code), Err("busy"));
    assert!(!f.folder.join("B.doc").exists(), "nothing written while busy");
    // nothing out of a folder
    let out = json!({ "document": "a1", "to": { "folder": "f1", "path": "../Cat.doc" } });
    assert_eq!(call("document.export", &out, Some(&app), &at).map_err(|e| e.code), Err("bad_arguments"));
    assert!(std::fs::read_dir(&scratch).map(|d| d.count()).unwrap_or(0) == 0, "no file left on its way");
}

#[test]
fn a_document_written_on_as_the_file_is_read_is_not_replaced() {
    let app = WrittenOn(Fake::with(&[("a1", "Cat", "meow"), ("a2", "Dog", "woof")]));
    let f = Folders::new("written-on");
    let (data, scratch) = (f.data(), f.scratch());
    let at = at!(f, data, scratch);
    std::fs::write(f.folder.join("Cat.doc"), b"DOC:Cat:purr").unwrap();
    let import = |to: &str, id: &str| {
        let mut args = json!({ "folder": "f1", "path": "Cat.doc" });
        args[to] = json!(id);
        call("gallery.import", &args, Some(&app), &at).map(|_| ()).map_err(|e| e.code)
    };
    assert_eq!(import("replace", "a1"), Err("busy"));
    assert_eq!(app.0.names(), ["Cat", "Dog"]);
    assert_eq!(std::fs::read_dir(&scratch).map(|d| d.count()).unwrap_or(0), 0, "no file left on its way");
    // beside it, or in the place of one nothing was done to, it comes in
    assert_eq!((import("beside", "a1"), import("replace", "a2")), (Ok(()), Ok(())));
}

#[test]
fn a_file_comes_in_as_a_new_document_beside_another_or_in_its_place() {
    let app = Fake::with(&[("a1", "Cat", "meow"), ("a2", "Dog", "woof")]);
    let f = Folders::new("import");
    let (data, scratch) = (f.data(), f.scratch());
    let at = at!(f, data, scratch);
    std::fs::write(f.folder.join("Bird.doc"), b"DOC:Bird:tweet").unwrap();
    std::fs::write(f.folder.join("Cat.doc"), b"DOC:Cat:purr").unwrap();
    // new, from the folder
    let new = call("gallery.import", &json!({ "folder": "f1", "path": "Bird.doc" }), Some(&app), &at).unwrap();
    assert_eq!((new["name"].as_str(), new["file_name"].as_str()), (Some("Bird"), Some("Bird")));
    assert!(new["document"].as_str().is_some() && new["revision"].as_str().is_some());
    // beside another, named after it came with a suffix
    let args = json!({ "folder": "f1", "path": "Cat.doc", "beside": "a1", "suffix": "from folder" });
    let copy = call("gallery.import", &args, Some(&app), &at).unwrap();
    assert_eq!(copy["name"], "Cat (from folder)");
    assert_eq!(copy["source_size"], 12);
    assert_eq!(copy["source_sha256"], crate::digest::sha256(b"DOC:Cat:purr"));
    // in another's place
    let args = json!({ "folder": "f1", "path": "Cat.doc", "replace": "a1" });
    call("gallery.import", &args, Some(&app), &at).unwrap();
    assert_eq!(app.names(), ["Cat", "Cat (from folder)", "Dog", "Bird"]);
    assert_eq!(app.docs.lock().unwrap()[0].bytes, b"purr");
    // handed over, named
    let handed = json!({ "data": crate::text::base64_encode(b"DOC:Fish:blub"), "file": "x.doc", "name": "Goldfish" });
    assert_eq!(call("gallery.import", &handed, Some(&app), &at).unwrap()["name"], "Goldfish");
    // from its own folder
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("Ant.doc"), b"DOC:Ant:tick").unwrap();
    assert_eq!(call("gallery.import", &json!({ "path": "Ant.doc" }), Some(&app), &at).unwrap()["name"], "Ant");
    // open: not in its place
    app.docs.lock().unwrap()[2].open = true;
    let open = json!({ "folder": "f1", "path": "Cat.doc", "replace": "a2" });
    assert_eq!(call("gallery.import", &open, Some(&app), &at).map_err(|e| e.code), Err("busy"));
    // what isn't a document, isn't there, or asks two things
    std::fs::write(f.folder.join("clip.mp4"), b"video").unwrap();
    let video = json!({ "folder": "f1", "path": "clip.mp4" });
    assert_eq!(call("gallery.import", &video, Some(&app), &at).map_err(|e| e.code), Err("unsupported"));
    let none = json!({ "folder": "f1", "path": "None.doc" });
    assert_eq!(call("gallery.import", &none, Some(&app), &at).map_err(|e| e.code), Err("not_found"));
    let both = json!({ "folder": "f1", "path": "Cat.doc", "replace": "a1", "beside": "a2" });
    assert_eq!(call("gallery.import", &both, Some(&app), &at).map_err(|e| e.code), Err("bad_arguments"));
    let unnamed = json!({ "data": crate::text::base64_encode(b"DOC:A:b") });
    assert_eq!(call("gallery.import", &unnamed, Some(&app), &at).map_err(|e| e.code), Err("bad_arguments"));
    assert!(std::fs::read_dir(&scratch).map(|d| d.count()).unwrap_or(0) == 0, "no file left on its way");
    // nothing in the folder was taken away
    let mut left: Vec<String> =
        std::fs::read_dir(&f.folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, ["Bird.doc", "Cat.doc", "clip.mp4"]);
}

const IMPORT_SOURCE: &[u8] = b"DOC:Bird:tweet";
const IMPORT_FOREIGN: &[u8] = b"DOC:Wolf:howl!";

#[derive(Clone, Copy, Debug)]
enum ReadStage {
    Complete,
    FailedWithLeaf,
    SubstituteDirectory,
    #[cfg(unix)]
    LinkedSource,
}

struct StagedProvider {
    scratch: PathBuf,
    mode: ReadStage,
    target: Mutex<Option<PathBuf>>,
}

impl StagedProvider {
    fn new(scratch: PathBuf, mode: ReadStage) -> Self {
        Self { scratch, mode, target: Mutex::new(None) }
    }

    fn target(&self) -> PathBuf {
        self.target.lock().unwrap().as_ref().unwrap().clone()
    }
}

fn substitute_source(path: &Path) -> PathBuf {
    let moved = path.with_file_name("retained-source");
    std::fs::rename(path, &moved).unwrap();
    std::fs::write(path, IMPORT_FOREIGN).unwrap();
    moved
}

impl FolderAccess for StagedProvider {
    fn list(&self, location: &str) -> Result<Vec<FolderEntry>, FolderError> {
        PlainFolderAccess.list(location)
    }

    fn read_whole(&self, location: &str, name: &str, to: &Path) -> Result<(), FolderError> {
        assert!(!to.exists(), "the provider must receive an absent leaf, not a reserved file");
        assert_eq!(to.parent().unwrap().parent(), Some(self.scratch.as_path()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(to.parent().unwrap()).unwrap().permissions().mode() & 0o077, 0);
        }
        *self.target.lock().unwrap() = Some(to.to_path_buf());
        match self.mode {
            ReadStage::FailedWithLeaf => {
                // The failed provider gives no proof of ownership of this occupant.
                std::fs::write(to, IMPORT_FOREIGN).unwrap();
                // i18n: literal — synthetic provider error.
                Err(FolderError::Failed("provider refused the read".into()))
            }
            #[cfg(unix)]
            ReadStage::LinkedSource => {
                std::os::unix::fs::symlink(Path::new(location).join(name), to).unwrap();
                Ok(())
            }
            _ => {
                // Actual desktop provider's partial-file-and-rename implementation.
                PlainFolderAccess.read_whole(location, name, to)?;
                if matches!(self.mode, ReadStage::SubstituteDirectory) {
                    let parent = to.parent().unwrap();
                    let moved = parent.with_extension("moved");
                    std::fs::rename(parent, &moved).unwrap();
                    std::fs::create_dir(parent).unwrap();
                    std::fs::write(to, IMPORT_FOREIGN).unwrap();
                }
                Ok(())
            }
        }
    }

    fn write_whole(&self, _: &str, _: &str, _: &Path) -> Result<FolderEntry, FolderError> {
        panic!("import must not write the provider file")
    }

    fn rename(&self, _: &str, _: &str, _: &str) -> Result<FolderEntry, FolderError> {
        panic!("import must not rename the provider file")
    }
}

#[test]
fn gallery_import_reserves_a_private_absent_leaf_and_keeps_source_receipts() {
    let app = Fake::default();
    let f = Folders::new("private-stage");
    let scratch = f.scratch();
    let source = f.folder.join("Source.doc");
    std::fs::write(&source, IMPORT_SOURCE).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    let foreign = scratch.join(format!(".passing-{}-1", std::process::id()));
    std::fs::write(&foreign, IMPORT_FOREIGN).unwrap();
    let provider = StagedProvider::new(scratch.clone(), ReadStage::Complete);
    let at = FolderCall { grants: &f.grants, access: Some(&provider), scratch: &scratch, data: None, storage: &Files };
    let entry = call("gallery.import", &json!({ "folder": "f1", "path": "Source.doc" }), Some(&app), &at).unwrap();
    assert_eq!(entry["name"], "Bird");
    assert_eq!(entry["source_size"].as_u64(), Some(IMPORT_SOURCE.len() as u64));
    assert_eq!(entry["source_sha256"], crate::digest::sha256(IMPORT_SOURCE));
    assert_eq!(app.docs.lock().unwrap()[0].bytes, b"tweet");
    assert!(!provider.target().parent().unwrap().exists(), "only our completed stage was removed");
    assert_eq!(std::fs::read(&source).unwrap(), IMPORT_SOURCE);
    assert_eq!(std::fs::read(&foreign).unwrap(), IMPORT_FOREIGN);
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 1);
}

#[test]
fn gallery_import_refuses_unadmitted_provider_failure_or_substituted_private_directory() {
    for mode in [
        ReadStage::FailedWithLeaf,
        ReadStage::SubstituteDirectory,
        #[cfg(unix)]
        ReadStage::LinkedSource,
    ] {
        let app = Fake::default();
        let f = Folders::new(&format!("private-stage-{mode:?}"));
        let scratch = f.scratch();
        let source = f.folder.join("Source.doc");
        std::fs::write(&source, IMPORT_SOURCE).unwrap();
        let provider = StagedProvider::new(scratch.clone(), mode);
        let at =
            FolderCall { grants: &f.grants, access: Some(&provider), scratch: &scratch, data: None, storage: &Files };
        let result = call("gallery.import", &json!({ "folder": "f1", "path": "Source.doc" }), Some(&app), &at);
        assert_eq!(result.map_err(|e| e.code), Err("refused"));
        assert!(app.names().is_empty());
        assert_eq!(std::fs::read(&source).unwrap(), IMPORT_SOURCE);
        let target = provider.target();
        match mode {
            ReadStage::FailedWithLeaf => assert_eq!(std::fs::read(target).unwrap(), IMPORT_FOREIGN),
            ReadStage::SubstituteDirectory => {
                assert_eq!(std::fs::read(&target).unwrap(), IMPORT_FOREIGN);
                let previous = target.parent().unwrap().with_extension("moved").join(target.file_name().unwrap());
                assert_eq!(std::fs::read(previous).unwrap(), IMPORT_SOURCE);
            }
            #[cfg(unix)]
            ReadStage::LinkedSource => {
                assert!(std::fs::symlink_metadata(&target).unwrap().file_type().is_symlink());
                assert_eq!(std::fs::read(target).unwrap(), IMPORT_SOURCE);
            }
            ReadStage::Complete => panic!("completed imports are not refusal cases"),
        }
    }
}

/// A same-path substitute appears after the source was fingerprinted, when the replacement's
/// existing document is checked again. The app must not receive the substitute.
struct BeforeImportSwap<'a> {
    app: Fake,
    provider: &'a StagedProvider,
    lists: Mutex<usize>,
}

impl DocumentAccess for BeforeImportSwap<'_> {
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError> {
        let mut calls = self.lists.lock().unwrap();
        *calls += 1;
        if *calls == 2 {
            let target = self.provider.target();
            assert_eq!(std::fs::read(&target).unwrap(), IMPORT_SOURCE);
            substitute_source(&target);
        }
        self.app.list()
    }

    fn export(&self, id: Option<&str>, format: &str, to: &Path) -> Result<Exported, DocumentError> {
        self.app.export(id, format, to)
    }

    fn import(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        self.app.import(from, file, placing, naming)
    }
}

#[test]
fn gallery_import_rechecks_same_path_file_after_fingerprint_before_app_import() {
    let f = Folders::new("private-stage-substitute");
    let scratch = f.scratch();
    let source = f.folder.join("Source.doc");
    std::fs::write(&source, IMPORT_SOURCE).unwrap();
    let provider = StagedProvider::new(scratch.clone(), ReadStage::Complete);
    // i18n: literal — synthetic artwork.
    let app = BeforeImportSwap { app: Fake::with(&[("a1", "Cat", "meow")]), provider: &provider, lists: Mutex::new(0) };
    let at = FolderCall { grants: &f.grants, access: Some(&provider), scratch: &scratch, data: None, storage: &Files };
    let result =
        call("gallery.import", &json!({ "folder": "f1", "path": "Source.doc", "replace": "a1" }), Some(&app), &at);
    assert_eq!(result.map_err(|e| e.code), Err("refused"));
    assert_eq!(*app.lists.lock().unwrap(), 2);
    // i18n: literal — synthetic artwork.
    assert_eq!(app.app.names(), ["Cat"]);
    assert_eq!(app.app.docs.lock().unwrap()[0].bytes, b"meow");
    let target = provider.target();
    assert_eq!(std::fs::read(&target).unwrap(), IMPORT_FOREIGN);
    assert_eq!(std::fs::read(target.with_file_name("retained-source")).unwrap(), IMPORT_SOURCE);
    assert_eq!(std::fs::read(source).unwrap(), IMPORT_SOURCE);
}

/// A foreign source substitutes at the old staging path just after the actual app has accepted
/// the original bytes. It is already published: refusal must prevent a successful association
/// without pretending nothing happened or deleting the foreign source.
struct AfterImportSwap {
    app: Fake,
    target: Mutex<Option<PathBuf>>,
}

impl DocumentAccess for AfterImportSwap {
    fn list(&self) -> Result<Vec<DocumentEntry>, DocumentError> {
        self.app.list()
    }

    fn export(&self, id: Option<&str>, format: &str, to: &Path) -> Result<Exported, DocumentError> {
        self.app.export(id, format, to)
    }

    fn import(
        &self,
        from: &Path,
        file: &str,
        placing: Placing<'_>,
        naming: Naming<'_>,
    ) -> Result<DocumentEntry, DocumentError> {
        let entry = self.app.import(from, file, placing, naming)?;
        substitute_source(from);
        *self.target.lock().unwrap() = Some(from.to_path_buf());
        Ok(entry)
    }
}

#[test]
fn gallery_import_reports_retained_when_admitted_source_substituted_after_publication() {
    for handed in [false, true] {
        let app = AfterImportSwap { app: Fake::default(), target: Mutex::new(None) };
        let f = Folders::new(&format!("private-stage-published-{handed}"));
        let scratch = f.scratch();
        let source = f.folder.join("Source.doc");
        std::fs::write(&source, IMPORT_SOURCE).unwrap();
        let provider = StagedProvider::new(scratch.clone(), ReadStage::Complete);
        let at =
            FolderCall { grants: &f.grants, access: Some(&provider), scratch: &scratch, data: None, storage: &Files };
        let args = if handed {
            json!({ "file": "Source.doc", "data": crate::text::base64_encode(IMPORT_SOURCE) })
        } else {
            json!({ "folder": "f1", "path": "Source.doc" })
        };
        let result = call("gallery.import", &args, Some(&app), &at).unwrap_err();
        assert_eq!(result.code, "retained");
        assert!(result.message.contains("d100"));
        assert_eq!(app.app.names(), ["Bird"]);
        assert_eq!(app.app.docs.lock().unwrap()[0].bytes, b"tweet");
        let target = app.target.lock().unwrap().take().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), IMPORT_FOREIGN);
        assert_eq!(std::fs::read(target.with_file_name("retained-source")).unwrap(), IMPORT_SOURCE);
        assert_eq!(std::fs::read(source).unwrap(), IMPORT_SOURCE);
    }
}

#[test]
fn direct_import_source_creation_is_exclusive_and_only_its_owned_file_is_removed() {
    let f = Folders::new("private-stage-direct");
    let scratch = f.scratch();
    let mut stage = PrivatePassing::reserve(&scratch).unwrap();
    let path = stage.path().to_path_buf();
    stage.write_bytes(IMPORT_SOURCE).unwrap();
    assert_eq!(stage.fingerprint().unwrap(), (IMPORT_SOURCE.len() as u64, crate::digest::sha256(IMPORT_SOURCE)));
    drop(stage);
    assert!(!path.parent().unwrap().exists());
    let mut stage = PrivatePassing::reserve(&scratch).unwrap();
    let path = stage.path().to_path_buf();
    stage.write_bytes(IMPORT_SOURCE).unwrap();
    let sibling = path.with_file_name("unadmitted-sibling");
    std::fs::write(&sibling, IMPORT_FOREIGN).unwrap();
    drop(stage);
    assert!(!path.exists());
    assert_eq!(std::fs::read(sibling).unwrap(), IMPORT_FOREIGN);

    let mut stage = PrivatePassing::reserve(&scratch).unwrap();
    let path = stage.path().to_path_buf();
    std::fs::write(&path, IMPORT_FOREIGN).unwrap();
    assert!(stage.write_bytes(IMPORT_SOURCE).is_err());
    drop(stage);
    assert_eq!(std::fs::read(path).unwrap(), IMPORT_FOREIGN);
}
