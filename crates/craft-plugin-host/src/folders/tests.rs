//! A plugin's granted folders: kept with it, reached through the app's way into folders, and
//! nothing else.

use super::*;

struct Files;

impl Storage for Files {}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("craft-folders-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn grants_are_kept_with_the_plugin_each_folder_once() {
    let store = dir("grants");
    let mut grants = Grants::read(&store, "jane.sync");
    assert_eq!(grants, Grants::default());
    let first = grants.grant("/a/folder", "Folder").unwrap();
    assert_eq!(grants.grant("/a/folder", "Again"), Some(first.clone()), "a folder granted again keeps its handle");
    let second = grants.grant("content://tree/x", "Drive").unwrap();
    assert_ne!(first, second);
    grants.write(&Files, &store, "jane.sync").unwrap();
    let read = Grants::read(&store, "jane.sync");
    assert_eq!(read, grants);
    assert_eq!(read.to_json(), json!([{ "folder": "f1", "label": "Folder" }, { "folder": "f2", "label": "Drive" }]));
    assert!(grants.revoke(&first) && !grants.revoke(&first));
    // one granted on its card, under the control's key
    grants.insert("folder", Grant { location: "/card/folder".into(), label: "Folder".into() });
    assert_eq!(grants.get("folder").map(|g| g.location.as_str()), Some("/card/folder"));
    assert!(grants.revoke("folder"));
    for n in 0..MOST_GRANTS {
        let _ = grants.grant(&format!("/many/{n}"), "Many");
    }
    assert_eq!(grants.all().count(), MOST_GRANTS);
    assert_eq!(grants.grant("/one/more", "More"), None);
    // a file that doesn't read is none
    std::fs::write(store.join("jane.sync").join(GRANTS_FILE), "{ not json").unwrap();
    assert_eq!(Grants::read(&store, "jane.sync"), Grants::default());
    let _ = std::fs::remove_dir_all(&store);
}

#[test]
fn folder_fingerprint_refuses_short_reads_and_a_changed_listing() {
    struct Changed {
        short: bool,
        read: std::sync::atomic::AtomicBool,
    }
    impl FolderAccess for Changed {
        fn list(&self, _: &str) -> Result<Vec<FolderEntry>, FolderError> {
            let modified_ms = if !self.short && self.read.load(std::sync::atomic::Ordering::SeqCst) { 2 } else { 1 };
            Ok(vec![FolderEntry { name: "A.doc".into(), size: 4, modified_ms }])
        }
        fn read_whole(&self, _: &str, _: &str, to: &Path) -> Result<(), FolderError> {
            self.read.store(true, std::sync::atomic::Ordering::SeqCst);
            std::fs::write(to, if self.short { &b"ab"[..] } else { &b"abcd"[..] }).unwrap();
            Ok(())
        }
        fn write_whole(&self, _: &str, _: &str, _: &Path) -> Result<FolderEntry, FolderError> {
            panic!("fingerprints must not write the remote file")
        }
        fn rename(&self, _: &str, _: &str, _: &str) -> Result<FolderEntry, FolderError> {
            panic!("fingerprints must not rename the remote file")
        }
    }
    let store = dir("fingerprint-fault");
    let scratch = store.join("scratch");
    let mut grants = Grants::default();
    let handle = grants.grant("provider", "Sync").unwrap();
    for short in [true, false] {
        let access = Changed { short, read: std::sync::atomic::AtomicBool::new(false) };
        let at = FolderCall { grants: &grants, access: Some(&access), scratch: &scratch, data: None, storage: &Files };
        let reply = call("files.fingerprint", &json!({ "folder": handle, "path": "A.doc" }), &at);
        assert_eq!(reply.map_err(|e| e.code), Err("refused"));
        assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);
    }
    let _ = std::fs::remove_dir_all(&store);
}

#[test]
fn a_granted_folder_s_files_are_listed_written_read_and_renamed_and_only_its_own() {
    let (store, folder) = (dir("store"), dir("folder"));
    let mut grants = Grants::default();
    let handle = grants.grant(&folder.to_string_lossy(), "Sync").unwrap();
    let scratch = store.join("jane.sync").join("scratch");
    let at = FolderCall {
        grants: &grants,
        access: Some(&PlainFolderAccess),
        scratch: &scratch,
        data: None,
        storage: &Files,
    };
    let on = |args: Value| {
        let mut args = args;
        args["folder"] = json!(handle);
        args
    };
    assert_eq!(call("files.list", &on(json!({})), &at), Ok(json!([])));
    let written =
        call("files.write", &on(json!({ "path": "Cat.art", "data": crate::text::base64_encode(b"cat") })), &at)
            .unwrap();
    assert_eq!((written["name"].as_str(), written["size"].as_u64()), (Some("Cat.art"), Some(3)));
    assert_eq!(std::fs::read(folder.join("Cat.art")).unwrap(), b"cat");
    let read = call("files.read", &on(json!({ "path": "Cat.art" })), &at).unwrap();
    assert_eq!(read["data"].as_str().and_then(crate::text::base64_decode), Some(b"cat".to_vec()));
    let proof = call("files.fingerprint", &on(json!({ "path": "Cat.art" })), &at).unwrap();
    assert_eq!(proof["sha256"], crate::digest::sha256(b"cat"));
    assert_eq!(proof["size"], 3);
    assert_eq!(proof["modified"], written["modified"]);
    assert_eq!(
        call("files.fingerprint", &json!({ "folder": "f9", "path": "Cat.art" }), &at).map_err(|e| e.code),
        Err("not_found")
    );
    assert_eq!(
        call("files.fingerprint", &on(json!({ "path": "../Cat.art" })), &at).map_err(|e| e.code),
        Err("bad_arguments")
    );
    let renamed = call("files.rename", &on(json!({ "path": "Cat.art", "to": "Dog.art" })), &at).unwrap();
    assert_eq!(renamed["name"], "Dog.art");
    let listed = call("files.list", &on(json!({})), &at).unwrap();
    assert_eq!(listed.as_array().map(Vec::len), Some(1));
    // nothing reaches out of the folder, or past what is granted
    for path in ["../out", "a/b", ".hidden", "", "c:x"] {
        let refused = call("files.write", &on(json!({ "path": path, "data": "" })), &at);
        assert_eq!(refused.map_err(|e| e.code), Err("bad_arguments"), "{path:?}");
    }
    assert_eq!(call("files.read", &on(json!({ "path": "None.art" })), &at).map_err(|e| e.code), Err("not_found"));
    let elsewhere = call("files.list", &json!({ "folder": "f9" }), &at);
    assert_eq!(elsewhere.map_err(|e| e.code), Err("not_found"));
    assert_eq!(call("files.folders", &json!({}), &at), Ok(json!([{ "folder": handle, "label": "Sync" }])));
    // no file left on its way
    assert!(std::fs::read_dir(&scratch).map(|d| d.count()).unwrap_or(0) == 0);
    // an app with no way into folders, a folder gone
    let none = FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &Files };
    assert_eq!(call("files.list", &on(json!({})), &none).map_err(|e| e.code), Err("unsupported"));
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(call("files.list", &on(json!({})), &at).map_err(|e| e.code), Err("unreachable"));
    let _ = std::fs::remove_dir_all(&store);
}

#[test]
fn a_file_is_copied_between_the_plugin_s_own_folder_and_a_granted_one_whole() {
    let (store, folder) = (dir("copy-store"), dir("copy-folder"));
    let mut grants = Grants::default();
    let handle = grants.grant(&folder.to_string_lossy(), "Sync").unwrap();
    let data = store.join("jane.sync").join("data");
    let scratch = store.join("jane.sync").join("scratch");
    std::fs::create_dir_all(data.join("exports")).unwrap();
    std::fs::write(data.join("exports").join("1.mp4"), b"video").unwrap();
    let at = FolderCall {
        grants: &grants,
        access: Some(&PlainFolderAccess),
        scratch: &scratch,
        data: Some(data.as_path()),
        storage: &Files,
    };
    // its own into the folder, under another name
    let into = json!({ "from": { "path": "exports/1.mp4" }, "to": { "folder": handle, "path": "Cat time-lapse.mp4" } });
    let written = call("files.copy", &into, &at).unwrap();
    assert_eq!((written["name"].as_str(), written["size"].as_u64()), (Some("Cat time-lapse.mp4"), Some(5)));
    assert!(written["modified"].as_i64().is_some());
    assert_eq!(std::fs::read(folder.join("Cat time-lapse.mp4")).unwrap(), b"video");
    // and back again, into a folder of its own made for it
    let back =
        json!({ "from": { "folder": handle, "path": "Cat time-lapse.mp4" }, "to": { "path": "kept/again.mp4" } });
    assert_eq!(call("files.copy", &back, &at).unwrap()["size"], 5);
    assert_eq!(std::fs::read(data.join("kept").join("again.mp4")).unwrap(), b"video");
    // nothing out of either, nor from what isn't there
    for (from, to) in [
        (json!({ "path": "../x" }), json!({ "path": "y" })),
        (json!({ "path": "exports/1.mp4" }), json!({ "folder": handle, "path": "../y" })),
        (json!({ "path": "exports/1.mp4" }), json!({ "path": "/abs" })),
    ] {
        let refused = call("files.copy", &json!({ "from": from, "to": to }), &at);
        assert_eq!(refused.map_err(|e| e.code), Err("bad_arguments"), "{from} {to}");
    }
    let none = json!({ "from": { "path": "exports/2.mp4" }, "to": { "path": "y" } });
    assert_eq!(call("files.copy", &none, &at).map_err(|e| e.code), Err("not_found"));
    let none = json!({ "from": { "folder": handle, "path": "None.mp4" }, "to": { "path": "y" } });
    assert_eq!(call("files.copy", &none, &at).map_err(|e| e.code), Err("not_found"));
    let ungranted = json!({ "from": { "path": "exports/1.mp4" }, "to": { "folder": "f9", "path": "y" } });
    assert_eq!(call("files.copy", &ungranted, &at).map_err(|e| e.code), Err("not_found"));
    // no file left on its way
    assert!(std::fs::read_dir(&scratch).map(|d| d.count()).unwrap_or(0) == 0);
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_folder_s_notes_are_kept_whole_where_its_grant_says_and_go_with_it() {
    let (store, folder) = (dir("notes-store"), dir("notes-folder"));
    let mut grants = Grants::read(&store, "jane.sync");
    let picked = grants.grant(&folder.to_string_lossy(), "Sync").unwrap();
    let card = store.join("jane.sync").join("chosen").join("jane.sync.folder.noted.json");
    grants.insert_noted(
        "folder",
        Grant { location: folder.to_string_lossy().into_owned(), label: "Card".into() },
        card.clone(),
    );
    let scratch = store.join("jane.sync").join("scratch");
    let at = FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &Files };
    for handle in [picked.as_str(), "folder"] {
        // nothing yet, then what was set, then nothing again (notes need no way into the folder)
        assert_eq!(call("files.note", &json!({ "folder": handle }), &at), Ok(json!({ "note": null })));
        let note = json!({ "files": { "Cat.art": { "size": 3 } } });
        assert_eq!(call("files.set_note", &json!({ "folder": handle, "note": note }), &at), Ok(json!({})));
        assert_eq!(call("files.note", &json!({ "folder": handle }), &at), Ok(json!({ "note": note })));
        assert_eq!(call("files.set_note", &json!({ "folder": handle, "note": null }), &at), Ok(json!({})));
        assert_eq!(call("files.note", &json!({ "folder": handle }), &at), Ok(json!({ "note": null })));
    }
    // a card's where the app keeps them; one picked in the plugin's own folder
    call("files.set_note", &json!({ "folder": "folder", "note": [1] }), &at).unwrap();
    assert_eq!(std::fs::read(&card).unwrap(), b"[1]");
    call("files.set_note", &json!({ "folder": picked, "note": [2] }), &at).unwrap();
    let kept = grants.notes_path(&picked).unwrap();
    assert_eq!(kept.parent(), Some(store.join("jane.sync").join(NOTES_FOLDER).as_path()));
    assert_eq!(std::fs::read(&kept).unwrap(), b"[2]");
    // An existing unreadable note is not a fresh grant; preserve its exact bytes.
    std::fs::write(&card, "{ not json").unwrap();
    assert_eq!(call("files.note", &json!({ "folder": "folder" }), &at).map_err(|e| e.code), Err("refused"));
    assert_eq!(std::fs::read(&card).unwrap(), b"{ not json");
    // Nor does an unexpected directory get reported as removed or as a missing receipt.
    std::fs::remove_file(&card).unwrap();
    std::fs::create_dir(&card).unwrap();
    std::fs::write(card.join("keep"), b"untouched").unwrap();
    assert_eq!(call("files.note", &json!({ "folder": "folder" }), &at).map_err(|e| e.code), Err("refused"));
    assert_eq!(
        call("files.set_note", &json!({ "folder": "folder", "note": null }), &at).map_err(|e| e.code),
        Err("refused")
    );
    assert_eq!(std::fs::read(card.join("keep")).unwrap(), b"untouched");
    let big = json!({ "folder": "folder", "note": "x".repeat(MOST_NOTE) });
    assert_eq!(call("files.set_note", &big, &at).map_err(|e| e.code), Err("too_big"));
    assert_eq!(call("files.note", &json!({ "folder": "f9" }), &at).map_err(|e| e.code), Err("not_found"));
    assert_eq!(call("files.set_note", &json!({ "folder": "folder" }), &at).map_err(|e| e.code), Err("bad_arguments"));
    // grants with nowhere to keep notes say so
    let mut homeless = Grants::default();
    let h = homeless.grant("/x", "X").unwrap();
    let at = FolderCall { grants: &homeless, access: None, scratch: &scratch, data: None, storage: &Files };
    assert_eq!(call("files.note", &json!({ "folder": h }), &at).map_err(|e| e.code), Err("unsupported"));
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&folder);
}

struct NoNoteRoom;
impl Storage for NoNoteRoom {
    fn write(&self, _path: &Path, _bytes: &[u8]) -> std::io::Result<()> {
        // i18n: literal — synthetic storage failure.
        Err(std::io::Error::other("no room for note"))
    }
}

struct NoteWrittenThenRefused;
impl Storage for NoteWrittenThenRefused {
    fn write_whole(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        Files.write_whole(path, bytes)?;
        // i18n: literal — synthetic ambiguous write outcome.
        Err(std::io::Error::other("note committed before receipt was lost"))
    }
}

#[test]
fn checked_folder_note_retry_requires_exact_raw_bytes_and_choice_generation() {
    let store = dir("checked-note");
    let scratch = store.join("scratch");
    let first = store.join("first.json");
    let second = store.join("second.json");
    // i18n: literal — synthetic folder label.
    let grant = Grant { location: "/synthetic/folder".into(), label: "Sync".into() };
    let mut grants = Grants::default();
    grants.insert_noted_generation("folder", grant.clone(), first.clone(), Some("first-choice"));
    std::fs::write(&first, b"[1]").unwrap();
    let at = FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &Files };
    let state = call("files.note_state", &json!({"folder":"folder"}), &at).unwrap();
    assert_eq!(state["note"], json!([1]));
    assert_eq!(state["revision"], crate::digest::sha256(b"[1]"));
    let update = json!({
        "folder":"folder", "generation":state["generation"], "expected_revision":state["revision"], "note":[2]
    });
    let full = FolderCall { storage: &NoNoteRoom, ..at };
    assert_eq!(call("files.set_note_checked", &update, &full).map_err(|e| e.code), Err("refused"));
    assert_eq!(std::fs::read(&first).unwrap(), b"[1]");
    assert_eq!(call("files.note_state", &json!({"folder":"folder"}), &full).unwrap(), state);
    let late =
        FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &NoteWrittenThenRefused };
    assert_eq!(call("files.set_note_checked", &update, &late).map_err(|e| e.code), Err("refused"));
    let confirmed = call("files.note_state", &json!({"folder":"folder"}), &late).unwrap();
    assert_eq!(confirmed["note"], json!([2]));
    assert_eq!(confirmed["revision"], crate::digest::sha256(b"[2]"));
    // Same parsed JSON, different actual saved bytes: no authority to overwrite a changed note.
    std::fs::write(&first, b"[ 1 ]").unwrap();
    let at = FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &Files };
    assert_eq!(call("files.set_note_checked", &update, &at).map_err(|e| e.code), Err("refused"));
    assert_eq!(std::fs::read(&first).unwrap(), b"[ 1 ]");
    std::fs::write(&first, b"[1]").unwrap();
    let written = call("files.set_note_checked", &update, &at).unwrap();
    assert_eq!(written["revision"], crate::digest::sha256(b"[2]"));
    assert_eq!(std::fs::read(&first).unwrap(), b"[2]");
    // A new card choice with the same initial bytes is still a different note owner.
    grants.insert_noted_generation("folder", grant.clone(), second.clone(), Some("second-choice"));
    std::fs::write(&second, b"[1]").unwrap();
    let at = FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &Files };
    assert_eq!(call("files.set_note_checked", &update, &at).map_err(|e| e.code), Err("refused"));
    assert_eq!(std::fs::read(&second).unwrap(), b"[1]");
    assert_eq!(std::fs::read(&first).unwrap(), b"[2]");
    // Existing legacy card note API is unchanged and cannot pretend to have a version.
    grants.insert_noted("folder", grant, second.clone());
    let at = FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &Files };
    let state = call("files.note_state", &json!({"folder":"folder"}), &at).unwrap();
    assert_eq!(state, json!({"note":[1], "generation":null, "revision":null}));
    assert_eq!(call("files.set_note_checked", &update, &at).map_err(|e| e.code), Err("unsupported"));
    assert_eq!(call("files.note", &json!({"folder":"folder"}), &at).unwrap(), json!({"note":[1]}));
    std::fs::remove_dir_all(store).unwrap();
}

#[test]
fn checked_folder_note_state_distinguishes_absence_and_actual_persisted_generic_grant() {
    let store = dir("checked-generic-note");
    let scratch = store.join("scratch");
    let mut grants = Grants::read(&store, "jane.sync");
    // i18n: literal — synthetic folder label.
    let handle = grants.grant("/synthetic/folder", "Sync").unwrap();
    grants.write(&Files, &store, "jane.sync").unwrap();
    let at = FolderCall { grants: &grants, access: None, scratch: &scratch, data: None, storage: &Files };
    let state = call("files.note_state", &json!({"folder":handle}), &at).unwrap();
    assert_eq!(state["revision"], "absent");
    assert!(state["generation"].as_str().unwrap().starts_with("grant:"));
    let update = json!({
        "folder":handle, "generation":state["generation"], "expected_revision":state["revision"], "note":[8]
    });
    let saved = call("files.set_note_checked", &update, &at).unwrap();
    assert_eq!(saved["revision"], crate::digest::sha256(b"[8]"));
    assert_eq!(call("files.set_note_checked", &update, &at).map_err(|e| e.code), Err("refused"));
    let delete = json!({
        "folder":handle, "generation":saved["generation"], "expected_revision":saved["revision"], "note":null
    });
    assert_eq!(call("files.set_note_checked", &delete, &at).unwrap()["revision"], "absent");
    assert_eq!(call("files.note_state", &json!({"folder":handle}), &at).unwrap(), state);
    std::fs::remove_dir_all(store).unwrap();
}

/// Failure deleting an old receipt is not permission to reuse its namespace. The old FolderCall
/// and a delayed Place cannot mutate either destination after revoke/regrant/restart.
#[test]
fn revoked_grant_generation_isolated_even_when_receipt_cleanup_cannot_succeed() {
    let store = dir("grant-custody-store");
    let a = dir("grant-custody-a");
    let b = dir("grant-custody-b");
    let a_location = a.to_string_lossy().into_owned();
    let b_location = b.to_string_lossy().into_owned();
    let scratch = store.join("jane.sync").join("scratch");
    assert_eq!(picked(&Files, &store, "jane.sync", 1, Some((&a_location, "A")))["folder"], "f1");
    let old = Grants::read(&store, "jane.sync");
    let note = old.notes_path("f1").unwrap();
    let old_at =
        FolderCall { grants: &old, access: Some(&PlainFolderAccess), scratch: &scratch, data: None, storage: &Files };
    call("files.set_note", &json!({ "folder": "f1", "note": [11] }), &old_at).unwrap();
    let command = json!({ "folder": "f1", "path": "Stale.txt" });
    let delayed = Place::of(&command, &old_at).unwrap();
    let source = store.join("payload");
    std::fs::write(&source, b"not for a revoked grant").unwrap();

    struct Failing;
    impl Storage for Failing {
        fn write(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
            Err(std::io::Error::other("simulated grant commit failure"))
        }
    }
    let old_table = std::fs::read(store.join("jane.sync").join(GRANTS_FILE)).unwrap();
    assert!(!revoke(&Failing, &store, "jane.sync", "f1"));
    assert!(!regrant(&Failing, &store, "jane.sync", "f1", &b_location, "B"));
    assert_eq!(std::fs::read(store.join("jane.sync").join(GRANTS_FILE)).unwrap(), old_table);
    assert_eq!(std::fs::read(&note).unwrap(), b"[11]");
    assert_eq!(call("files.note", &json!({ "folder": "f1" }), &old_at), Ok(json!({ "note": [11] })));

    // A real non-removable-as-a-file object witnesses failed best-effort cleanup portably.
    std::fs::remove_file(&note).unwrap();
    std::fs::create_dir(&note).unwrap();
    std::fs::write(note.join("old-receipt"), b"A retained").unwrap();
    assert!(revoke(&Files, &store, "jane.sync", "f1"));
    assert_eq!(picked(&Files, &store, "jane.sync", 2, Some((&b_location, "B")))["folder"], "f1");
    let reopened = Grants::read(&store, "jane.sync");
    let fresh = reopened.notes_path("f1").unwrap();
    assert_ne!(fresh, note);
    assert!(!fresh.exists());
    let at = FolderCall {
        grants: &reopened,
        access: Some(&PlainFolderAccess),
        scratch: &scratch,
        data: None,
        storage: &Files,
    };
    assert_eq!(call("files.note", &json!({ "folder": "f1" }), &at), Ok(json!({ "note": null })));
    assert_eq!(call("files.note", &json!({ "folder": "f1" }), &old_at).map_err(|e| e.code), Err("refused"));
    assert_eq!(
        call("files.set_note", &json!({ "folder": "f1", "note": [12] }), &old_at).map_err(|e| e.code),
        Err("refused")
    );
    assert_eq!(
        call("files.set_note", &json!({ "folder": "f1", "note": null }), &old_at).map_err(|e| e.code),
        Err("refused")
    );
    assert_eq!(delayed.write_from(&source, &Files).map_err(|e| e.code), Err("refused"));
    assert!(!a.join("Stale.txt").exists() && !b.join("Stale.txt").exists());
    assert_eq!(std::fs::read(note.join("old-receipt")).unwrap(), b"A retained");

    call("files.set_note", &json!({ "folder": "f1", "note": [21] }), &at).unwrap();
    assert!(regrant(&Files, &store, "jane.sync", "f1", &b_location, "B again"));
    let same = Grants::read(&store, "jane.sync");
    assert!(same.same_grant_generations(&reopened));
    assert_eq!(same.notes_path("f1"), Some(fresh.clone()));
    assert_eq!(call("files.note", &json!({ "folder": "f1" }), &at), Ok(json!({ "note": [21] })));

    // Returning to a formerly granted location creates a genuinely different incarnation.
    assert!(regrant(&Files, &store, "jane.sync", "f1", &a_location, "A again"));
    let third = Grants::read(&store, "jane.sync");
    assert_ne!(third.notes_path("f1"), Some(note.clone()));
    assert_ne!(third.notes_path("f1"), Some(fresh));
    let anew =
        FolderCall { grants: &third, access: Some(&PlainFolderAccess), scratch: &scratch, data: None, storage: &Files };
    assert_eq!(call("files.note", &json!({ "folder": "f1" }), &anew), Ok(json!({ "note": null })));
    assert_eq!(std::fs::read(note.join("old-receipt")).unwrap(), b"A retained");
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn legacy_live_grant_preserves_its_note_on_same_location_reauthorization() {
    let store = dir("legacy-grant");
    let a = dir("legacy-grant-a");
    let b = dir("legacy-grant-b");
    let a_location = a.to_string_lossy().into_owned();
    let b_location = b.to_string_lossy().into_owned();
    let home = store.join("jane.sync");
    std::fs::create_dir_all(home.join(NOTES_FOLDER)).unwrap();
    std::fs::write(home.join(GRANTS_FILE), json!({"f1":{"location":a_location,"label":"Legacy"}}).to_string()).unwrap();
    let old = home.join(NOTES_FOLDER).join("f1.json");
    std::fs::write(&old, b"[1]").unwrap();
    assert_eq!(Grants::read(&store, "jane.sync").notes_path("f1"), Some(old.clone()));
    assert!(regrant(&Files, &store, "jane.sync", "f1", &a_location, "Same"));
    assert_eq!(Grants::read(&store, "jane.sync").notes_path("f1"), Some(old.clone()));
    assert_eq!(std::fs::read(&old).unwrap(), b"[1]");
    assert!(regrant(&Files, &store, "jane.sync", "f1", &b_location, "Different"));
    let current = Grants::read(&store, "jane.sync").notes_path("f1").unwrap();
    assert_ne!(current, old);
    assert!(!current.exists());
    // A malformed durable grant file must not be replaced by an apparently fresh selection.
    std::fs::write(home.join(GRANTS_FILE), b"{ corrupt").unwrap();
    assert_eq!(picked(&Files, &store, "jane.sync", 3, Some((&a_location, "A")))["folder"], Value::Null);
    assert_eq!(std::fs::read(home.join(GRANTS_FILE)).unwrap(), b"{ corrupt");
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn an_update_keeps_a_plugin_s_folders_and_their_notes() {
    // (the apps keep what `KEPT_BESIDE` names through an update, and delete the rest beside the
    // version they put in place)
    assert!(crate::package::KEPT_BESIDE.contains(&GRANTS_FILE));
    assert!(crate::package::KEPT_BESIDE.contains(&NOTES_FOLDER));
    let store = dir("kept-beside");
    let mut grants = Grants::read(&store, "jane.sync");
    let handle = grants.grant("/a/folder", "Folder").unwrap();
    let notes = grants.notes_path(&handle).unwrap();
    assert_eq!(notes.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()), Some(NOTES_FOLDER));
    assert_eq!(notes.parent().and_then(Path::parent), Some(store.join("jane.sync").as_path()));
    let _ = std::fs::remove_dir_all(&store);
}

/// A platform whose folder picker shows (or not), noting what it was asked.
struct Picker {
    shows: bool,
    asked: std::sync::Mutex<Vec<(String, u64)>>,
}

impl crate::app::PluginPlatform for Picker {
    fn wake(&self) {}

    fn fetch(&self, _: crate::app::Request) -> crate::app::Response {
        crate::app::Response::default()
    }

    fn pick_file(&self, _: &str, _: u64, _: &[String]) -> bool {
        false
    }

    fn pick_folder(&self, plugin: &str, request: u64) -> bool {
        self.asked.lock().unwrap().push((plugin.to_owned(), request));
        self.shows
    }

    fn say(&self, _: &str) {}
}

#[test]
fn a_folder_picked_for_a_plugin_is_granted_to_it_kept_and_can_be_taken_back() {
    let (store, folder) = (dir("pick-store"), dir("pick-folder"));
    let picker = Picker { shows: true, asked: std::sync::Mutex::new(Vec::new()) };
    assert_eq!(pick_folder(Some(&picker), "jane.sync", 7), Ok(json!({ "request": 7 })));
    assert_eq!(*picker.asked.lock().unwrap(), [("jane.sync".to_owned(), 7)]);
    // picked: granted, kept, told by its handle
    let location = folder.to_string_lossy().into_owned();
    let told = picked(&Files, &store, "jane.sync", 7, Some((&location, "Sync")));
    assert_eq!(told, json!({ "type": "folder_picked", "request": 7, "folder": "f1", "label": "Sync" }));
    let grants = Grants::read(&store, "jane.sync");
    assert_eq!(grants.get("f1").map(|g| g.location.as_str()), Some(location.as_str()));
    // picked again: the same handle; cancelled: none
    let again = picked(&Files, &store, "jane.sync", 8, Some((&location, "Sync")));
    assert_eq!(again["folder"], "f1");
    assert_eq!(
        picked(&Files, &store, "jane.sync", 9, None),
        json!({ "type": "folder_picked", "request": 9, "folder": null })
    );
    assert_eq!(picked(&Files, &store, "jane.sync", 9, Some(("", "Nothing")))["folder"], Value::Null);
    // its files reached by the handle, and its notes kept
    let scratch = store.join("jane.sync").join("scratch");
    let at = FolderCall {
        grants: &grants,
        access: Some(&PlainFolderAccess),
        scratch: &scratch,
        data: None,
        storage: &Files,
    };
    assert_eq!(call("files.list", &json!({ "folder": "f1" }), &at), Ok(json!([])));
    call("files.set_note", &json!({ "folder": "f1", "note": [1] }), &at).unwrap();
    let notes = grants.notes_path("f1").unwrap();
    assert!(notes.is_file());
    // picked again on the card, the same folder: its handle and notes kept
    assert!(regrant(&Files, &store, "jane.sync", "f1", &location, "Sync again"));
    assert!(notes.is_file());
    assert_eq!(Grants::read(&store, "jane.sync").get("f1").map(|g| g.label.as_str()), Some("Sync again"));
    // another folder in its place: the handle reaches it, the old folder's notes gone
    let other = dir("pick-other");
    let elsewhere = other.to_string_lossy().into_owned();
    assert!(regrant(&Files, &store, "jane.sync", "f1", &elsewhere, "Other"));
    assert!(!notes.exists());
    let grants = Grants::read(&store, "jane.sync");
    assert_eq!(grants.get("f1").map(|g| g.location.as_str()), Some(elsewhere.as_str()));
    // nothing granted under a handle, or nowhere: nothing changes
    assert!(!regrant(&Files, &store, "jane.sync", "f9", &location, "None"));
    assert!(!regrant(&Files, &store, "jane.sync", "f1", "", "Nowhere"));
    assert_eq!(Grants::read(&store, "jane.sync"), grants);
    // The old FolderCall still reaches its captured generation only; it cannot mutate B.
    assert_eq!(
        call("files.set_note", &json!({ "folder": "f1", "note": [2] }), &at).map_err(|e| e.code),
        Err("refused")
    );
    let at = FolderCall {
        grants: &grants,
        access: Some(&PlainFolderAccess),
        scratch: &scratch,
        data: None,
        storage: &Files,
    };
    call("files.set_note", &json!({ "folder": "f1", "note": [2] }), &at).unwrap();
    let notes = grants.notes_path("f1").unwrap();
    // taken back: gone, with its notes; taking it back again does nothing
    assert!(revoke(&Files, &store, "jane.sync", "f1"));
    assert!(Grants::read(&store, "jane.sync").get("f1").is_none() && !notes.exists());
    assert!(!revoke(&Files, &store, "jane.sync", "f1"));
    // an app that can't show a picker says so
    let none = Picker { shows: false, asked: std::sync::Mutex::new(Vec::new()) };
    assert_eq!(pick_folder(Some(&none), "jane.sync", 1).map_err(|e| e.code), Err("unsupported"));
    assert_eq!(pick_folder(None, "jane.sync", 1).map_err(|e| e.code), Err("unsupported"));
    let _ = std::fs::remove_dir_all(&store);
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn file_names_in_a_folder_reach_nothing_else() {
    for name in ["Cat.procraft", "a b (2).png", "émoji ✓.txt"] {
        assert!(plain_name(name), "{name}");
    }
    for name in ["", ".", "..", ".x", "a/b", "a\\b", "c:", "a\0b", "a\nb"] {
        assert!(!plain_name(name), "{name:?}");
    }
    assert!(!plain_name(&"x".repeat(256)));
}
