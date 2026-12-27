//! Local artwork-title provenance. Raw names are used by storage, exports and plugins.
use crate::DEFAULT_NAME;

/// A persisted receipt is explicit provenance, never guessed from the name's text.
/// The exact raw value also guards old-reader renames which may leave unknown fields behind.
pub(crate) fn generated(raw: &str, receipt: Option<&str>) -> bool {
    !raw.trim().is_empty() && raw.len() <= 1024 && receipt == Some(raw)
}

pub(crate) fn receipt(raw: &str, generated: bool) -> Option<String> {
    (generated && raw.len() <= 1024 && !raw.trim().is_empty()).then(|| raw.to_owned())
}

/// Read a small optional receipt without retaining a malformed/unknown object or array. Older
/// files have no field. A corrupt field is not title provenance and cannot hide the raw name.
pub(crate) fn deserialize_receipt<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
    struct Read;
    impl<'de> Visitor<'de> for Read {
        type Value = Option<String>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an optional artwork title receipt")
        }
        fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Self::Value, E> {
            Ok((!text.trim().is_empty() && text.len() <= 1024).then(|| text.to_owned()))
        }
        fn visit_string<E: serde::de::Error>(self, text: String) -> Result<Self::Value, E> {
            Ok((!text.trim().is_empty() && text.len() <= 1024).then_some(text))
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok(None)
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(None)
        }
    }
    d.deserialize_any(Read)
}

pub(crate) fn display_with_default<'a>(raw: &'a str, generated: bool, untitled: &'a str) -> &'a str {
    if generated { untitled } else { raw }
}

pub(crate) fn display(raw: &str, generated: bool) -> String {
    display_with_default(raw, generated, crate::tr(DEFAULT_NAME)).to_owned()
}

/// Preserve the historical name normalization at call sites using it. Empty explicitly requests
/// an unnamed artwork; an authored value identical to the fallback still has authored origin.
pub(crate) fn normalized(name: &str, fallback: &str) -> (String, bool) {
    if name.trim().is_empty() { (fallback.to_owned(), true) } else { (name.trim().chars().take(256).collect(), false) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CanvasSession, ThumbnailImage,
        gallery::{ArtworkStore, GalleryEntry},
    };
    use serde_json::Value;
    use std::{fs, path::Path, sync::Arc};

    fn save(store: &ArtworkStore, s: Arc<CanvasSession>) -> String {
        let dir = store.new_folder(None);
        s.save(dir.clone()).expect("save title fixture");
        s.release_canvas();
        drop(s);
        dir
    }

    fn header(dir: &str) -> Value {
        serde_json::from_slice(&fs::read(Path::new(dir).join("artwork.json")).unwrap()).unwrap()
    }

    fn shown(store: &ArtworkStore, dir: &str) -> crate::gallery::GalleryArtwork {
        store
            .list(None)
            .into_iter()
            .find_map(|e| match e {
                GalleryEntry::Artwork { artwork } if artwork.dir == dir => Some(artwork),
                _ => None,
            })
            .expect("published title fixture")
    }

    #[test]
    fn explicit_untitled_provenance_survives_native_save_open_duplicate_and_rename() {
        let root = std::env::temp_dir().join(format!("menrva-title-origin-{}", crate::gallery::fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let generated = save(&store, CanvasSession::new(8, 8));
        let authored =
            save(&store, CanvasSession::new_custom(8, 8, 72., vec![1., 1., 1.], true, DEFAULT_NAME.to_owned()));
        assert_eq!(header(&generated)["name"], DEFAULT_NAME);
        assert_eq!(header(&authored)["name"], DEFAULT_NAME);
        assert_eq!(header(&generated)["generated_untitled_name"], DEFAULT_NAME);
        assert!(header(&authored).get("generated_untitled_name").is_none());
        assert!(shown(&store, &generated).generated_untitled);
        assert!(!shown(&store, &authored).generated_untitled);

        // Same stored text, different explicit provenance; ordinary/read-only reopen both carry it.
        for dir in [&generated, &authored] {
            let expected = dir == &generated;
            let reopened = CanvasSession::open(dir.clone()).expect("ordinary reopen");
            assert_eq!(reopened.name(), DEFAULT_NAME);
            assert_eq!(reopened.shared.lock().generated_untitled, expected);
            assert_eq!(reopened.display_name(), display(DEFAULT_NAME, expected));
            reopened.release_canvas();
            drop(reopened);
            let read = CanvasSession::open_to_read(dir.clone()).expect("read-only reopen");
            assert_eq!(read.shared.lock().generated_untitled, expected);
            read.release_canvas();
        }

        let copy = store.duplicate(generated.clone());
        assert!(!copy.is_empty());
        assert_eq!(header(&copy)["generated_untitled_name"], DEFAULT_NAME);
        assert!(shown(&store, &copy).generated_untitled);
        assert_eq!(shown(&store, &copy).name, shown(&store, &generated).name);

        // Explicit Gallery rename to the same raw text retires the marker and increments the
        // storage change count; neither original nor authored sibling is affected.
        let changes = header(&copy)["changes"].as_u64().unwrap_or(0);
        store.rename(copy.clone(), DEFAULT_NAME.to_owned());
        assert_eq!(header(&copy)["changes"].as_u64(), Some(changes + 1));
        assert!(header(&copy).get("generated_untitled_name").is_none());
        assert!(!shown(&store, &copy).generated_untitled);
        assert!(shown(&store, &generated).generated_untitled);

        // A stale receipt left by an older JSON-only rename cannot conceal the authored title.
        let stale = store.duplicate(generated.clone());
        let mut json = header(&stale);
        json["name"] = Value::String("模型: {0} / Study".into());
        fs::write(Path::new(&stale).join("artwork.json"), json.to_string()).unwrap();
        assert!(!shown(&store, &stale).generated_untitled);
        assert_eq!(shown(&store, &stale).display_name(), "模型: {0} / Study");
        let stale_session = CanvasSession::open(stale.clone()).expect("stale marker reopen");
        assert_eq!(stale_session.display_name(), "模型: {0} / Study");
        stale_session.release_canvas();
        drop(stale_session);

        // The live editor's explicit rename has identical origin semantics and leaves raw filename
        // input unchanged. The next actual save removes the now obsolete provenance receipt.
        let open = CanvasSession::open(generated.clone()).expect("rename in open artwork");
        assert!(!open.set_name("  ".into()));
        assert!(open.shared.lock().generated_untitled);
        assert!(open.set_name(DEFAULT_NAME.to_owned()));
        assert!(!open.shared.lock().generated_untitled);
        assert_eq!(open.name(), DEFAULT_NAME);
        open.save(generated.clone()).expect("save explicit title");
        open.release_canvas();
        drop(open);
        assert!(header(&generated).get("generated_untitled_name").is_none());
        assert!(!shown(&store, &generated).generated_untitled);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_receipt_is_ignored_without_turning_an_authored_title_into_a_generated_one() {
        #[derive(serde::Deserialize)]
        struct Header {
            #[serde(default, deserialize_with = "super::deserialize_receipt")]
            generated_untitled_name: Option<String>,
        }
        let values = [
            serde_json::json!(null),
            serde_json::json!(true),
            serde_json::json!(42),
            serde_json::json!({"future": "kind"}),
            serde_json::json!([DEFAULT_NAME]),
            serde_json::json!(" ".repeat(2048)),
        ];
        for value in values {
            let header: Header = serde_json::from_value(serde_json::json!({
                "generated_untitled_name": value
            }))
            .unwrap();
            assert!(!generated(DEFAULT_NAME, header.generated_untitled_name.as_deref()));
        }
        let header: Header = serde_json::from_str("{}").unwrap();
        assert!(header.generated_untitled_name.is_none());
        let exact: Header = serde_json::from_value(serde_json::json!({
            "generated_untitled_name": DEFAULT_NAME
        }))
        .unwrap();
        assert!(generated(DEFAULT_NAME, exact.generated_untitled_name.as_deref()));
    }

    #[test]
    fn canvas_info_only_normalizes_edited_metadata_at_unicode_scalar_boundaries() {
        let root = std::env::temp_dir().join(format!("menrva-canvas-info-unicode-{}", crate::gallery::fresh_name()));
        fs::create_dir_all(&root).unwrap();
        let store = ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let doc = menrva_engine::document::Document::new(8, 8);
        let imported_name = format!("  {}  ", "絵".repeat(300));
        let imported_author = format!("\u{a0}{}  ", "🦉".repeat(300));
        let file = root.join("legacy.procraft");
        fs::write(
            &file,
            menrva_engine::native::write(&menrva_engine::native::Export {
                document: &doc,
                pixels: &std::collections::HashMap::new(),
                composite: &[255; 8 * 8 * 4],
                thumbnail_png: &[],
                name: &imported_name,
                author: &imported_author,
                strokes: 0,
                tracked_seconds: 0.,
                seed: 51,
                time_lapse: None,
                reference: None,
                reference_picture: None,
                turns: 0,
            }),
        )
        .unwrap();
        let opened = CanvasSession::open_package(file.to_string_lossy().into_owned()).expect("actual legacy package");
        assert_eq!(opened.name(), imported_name);
        assert_eq!(opened.artwork_info().author, imported_author);
        let before = opened.edits();
        opened.set_canvas_info_text_edits(None, None);
        assert_eq!(opened.edits(), before);
        let dir = save(&store, opened);
        assert_eq!(header(&dir)["name"], imported_name);
        assert_eq!(header(&dir)["info"]["author"], imported_author);

        // A separate author-only save retains the full original imported title.
        let author_only = CanvasSession::open(dir.clone()).expect("author-only legacy metadata");
        author_only.set_canvas_info_text_edits(None, Some("edited author".into()));
        assert_eq!(author_only.name(), imported_name);
        let author_only_dir = save(&store, author_only);
        assert_eq!(header(&author_only_dir)["name"], imported_name);
        assert_eq!(header(&author_only_dir)["info"]["author"], "edited author");

        let s = CanvasSession::open(dir.clone()).expect("actual saved legacy metadata");
        // Editing only the title leaves the full legacy author untouched, including its spaces.
        let emoji = format!("{}🦉", "a".repeat(255));
        s.set_canvas_info_text_edits(Some(format!("\u{a0}{emoji}x\u{3000}")), None);
        assert_eq!(s.name(), emoji);
        assert_eq!(s.artwork_info().author, imported_author);
        s.save(dir.clone()).expect("save title only");
        assert_eq!(header(&dir)["info"]["author"], imported_author);

        // Editing only the author preserves the exact title. These are scalar, not grapheme,
        // boundaries: both BMP combining marks and non-BMP/ZWJ scalars are counted individually.
        let combining = format!("{}e\u{301}", "b".repeat(254));
        let joint = format!("{}👩\u{200d}🔬", "c".repeat(253));
        let partial_joint = format!("{}👩\u{200d}", "d".repeat(254));
        let boundary_space = format!("{} ", "x".repeat(255));
        for (given, expected) in [
            (format!("  {combining}x  "), combining),
            (format!("{joint}x"), joint),
            (format!("{partial_joint}🔬"), partial_joint),
            (format!("{boundary_space}y"), boundary_space.clone()),
        ] {
            s.set_canvas_info_text_edits(None, Some(given));
            assert_eq!(s.artwork_info().author, expected);
            assert_eq!(s.artwork_info().author.chars().count(), 256);
            assert_eq!(s.name(), emoji);
        }
        // Taking the scalar prefix after trimming may itself end in a space; unrelated
        // Done must not trim it again. The mobile draft must pass the whole explicit input.
        s.set_canvas_info_text_edits(None, None);
        assert_eq!(s.artwork_info().author, boundary_space);

        // No implicit normalization of canonically equivalent forms.
        s.set_canvas_info_text_edits(Some("é".into()), Some("e\u{301}".into()));
        assert_eq!(s.name().as_bytes(), "é".as_bytes());
        s.set_canvas_info_text_edits(Some("e\u{301}".into()), Some("é".into()));
        assert_eq!(s.name().as_bytes(), "e\u{301}".as_bytes());
        assert_eq!(s.artwork_info().author.as_bytes(), "é".as_bytes());
        s.set_canvas_info_text_edits(Some(" \u{a0} ".into()), Some(String::new()));
        assert_eq!(s.name(), "e\u{301}");
        assert_eq!(s.artwork_info().author, "");
        s.save(dir.clone()).expect("save explicitly edited metadata");
        s.release_canvas();
        drop(s);
        let again = CanvasSession::open(dir.clone()).expect("edited metadata reopen");
        assert_eq!(again.name().as_bytes(), "e\u{301}".as_bytes());
        assert_eq!(again.artwork_info().author, "");
        again.release_canvas();
        drop(again);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn actual_unnamed_picture_and_package_import_do_not_infer_from_authored_title() {
        let picture = || ThumbnailImage { width: 8, height: 8, rgba: vec![200; 8 * 8 * 4] };
        let generated = CanvasSession::from_image(picture(), String::new());
        let authored = CanvasSession::from_image(picture(), DEFAULT_NAME.to_owned());
        assert_eq!(generated.name(), authored.name());
        assert!(generated.shared.lock().generated_untitled);
        assert!(!authored.shared.lock().generated_untitled);
        let localized = CanvasSession::from_image_untitled(picture());
        assert!(localized.shared.lock().generated_untitled);
        let preset = CanvasSession::new_custom_untitled(8, 8, 72., vec![1., 1., 1.], true);
        assert!(preset.shared.lock().generated_untitled);
        let filename = CanvasSession::from_image(picture(), "模型: {0}.png".into());
        assert_eq!(filename.name(), "模型: {0}.png");
        assert_eq!(filename.display_name(), "模型: {0}.png");

        // Same actual package writer, document, canvas/pixels, and storage except source title.
        // The existing interchange format stores names, not local origin; an explicit nonempty
        // package title including the exact default phrase remains opaque on import.
        let root = std::env::temp_dir().join(format!("menrva-title-import-{}", crate::gallery::fresh_name()));
        fs::create_dir_all(&root).unwrap();
        let store = ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let doc = menrva_engine::document::Document::new(8, 8);
        let mut paths = Vec::new();
        for (i, name) in ["", DEFAULT_NAME, "模型: {0}.png"].iter().enumerate() {
            let package = root.join(format!("source-{i}.procraft"));
            let bytes = menrva_engine::native::write(&menrva_engine::native::Export {
                document: &doc,
                pixels: &std::collections::HashMap::new(),
                composite: &[255; 8 * 8 * 4],
                thumbnail_png: &[],
                name,
                author: "",
                strokes: 0,
                tracked_seconds: 0.,
                seed: 51,
                time_lapse: None,
                reference: None,
                reference_picture: None,
                turns: 0,
            });
            fs::write(&package, bytes).unwrap();
            let s = CanvasSession::open_package(package.to_string_lossy().into_owned()).expect("actual source package");
            assert_eq!(s.shared.lock().generated_untitled, i == 0);
            assert_eq!(s.name(), if i == 0 { DEFAULT_NAME } else { *name });
            assert_eq!(s.info().width, 8);
            let dir = save(&store, s);
            assert_eq!(shown(&store, &dir).generated_untitled, i == 0);
            assert_eq!(header(&dir).get("generated_untitled_name").is_some(), i == 0);
            paths.push(dir);
        }
        assert_eq!(header(&paths[0])["name"], header(&paths[1])["name"]);
        assert_eq!(header(&paths[0])["document"], header(&paths[1])["document"]);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
}
