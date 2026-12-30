//! Native privacy custody: exact session routes and real public/private readbacks.
use super::*;
use crate::history_size_tests::{new_canvas, opened};
use menrva_gpu::Gpu;

#[derive(Debug, PartialEq)]
struct Snapshot {
    doc: Document,
    pixels: Vec<(LayerId, Vec<u8>)>,
    steps: u64,
    undo: usize,
    revision: u64,
}

fn snapshot(s: &CanvasSession) -> Snapshot {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render_finished(gpu, &mut st.doc);
    Snapshot {
        doc: st.doc.clone(),
        pixels: st.doc.pixel_layer_ids().map(|id| (id, canvas.read_layer(gpu, id).unwrap())).collect(),
        steps: canvas.steps_made(),
        undo: canvas.undo_steps(),
        revision: st.revision,
    }
}

fn picture(s: &CanvasSession, colour: [u8; 4], private: bool) -> u64 {
    s.insert_image(ThumbnailImage { width: 32, height: 32, rgba: colour.repeat(32 * 32) }, private).unwrap()
}

fn marker(s: &CanvasSession, id: u64) -> bool {
    s.layers().iter().find(|l| l.id == id).unwrap().private
}

fn middle(img: &ThumbnailImage) -> [u8; 4] {
    let i = ((img.height / 2 * img.width + img.width / 2) * 4) as usize;
    img.rgba[i..i + 4].try_into().unwrap()
}

#[test]
fn actual_selection_copy_keeps_source_effective_privacy_in_public_frames_and_gallery() {
    use crate::SelectionJoin;
    use crate::history_size_tests::{folder, text};
    let gpu = Gpu::headless().expect("native Selection Copy privacy custody requires GPU"); // i18n: literal
    for case in 0..4 {
        let s = new_canvas(&gpu, 32, 32);
        let public = picture(&s, [0, 0, 255, 255], false);
        let red = picture(&s, [255, 0, 0, 255], matches!(case, 0 | 3));
        let source = if case == 2 {
            let blank = s.add_layer();
            let group = s.combine_down(blank).unwrap();
            assert!(s.shared.lock().doc.set_private(LayerId(group), true));
            assert!(!marker(&s, red));
            red
        } else if case == 3 {
            let mask = s.add_mask(red).unwrap();
            assert!(!marker(&s, mask));
            mask
        } else {
            red
        };
        let private = case != 1;
        assert!(s.select_layer(source));
        assert_eq!(s.shared.lock().doc.effective_raster_private(LayerId(source)), Some(private));
        s.select_shape(false, 0., 0., 32., 32., SelectionJoin::Add);
        let before = snapshot(&s);
        let public_before = s.time_lapse_frame(32).unwrap();
        assert_eq!(middle(&public_before), if private { [0, 0, 255, 255] } else { [255, 0, 0, 255] });
        let copy = s.copy_selection_to_layer().expect("native proved private selection copy"); // i18n: literal
        assert_ne!(copy, 0);
        let expected = if case == 3 { [255; 4] } else { [255, 0, 0, 255] };
        let copied = snapshot(&s);
        assert_eq!(copied.undo, before.undo + 1);
        assert_eq!(copied.doc.current(), LayerId(copy));
        assert_eq!(copied.doc.effective_raster_private(LayerId(copy)), Some(private));
        assert_eq!(marker(&s, copy), private);
        assert!(!marker(&s, public));
        assert_eq!(copied.pixels.iter().find(|row| row.0 == LayerId(copy)).unwrap().1, expected.repeat(32 * 32));
        assert_eq!(s.time_lapse_frame(32).unwrap(), public_before);
        assert!(s.undo().is_some());
        let restored = snapshot(&s);
        let mut old_doc = before.doc.clone();
        old_doc.keep_ids_from(&restored.doc);
        assert_eq!(restored.doc, old_doc);
        assert_eq!(restored.pixels, before.pixels);
        assert!(s.redo().is_some());
        assert_eq!(marker(&s, copy), private);
        assert_eq!(s.time_lapse_frame(32).unwrap(), public_before);
        // Hide the original red source so only the actual copied pixels
        // remain over blue. Inherited privacy (private group or private
        // mask owner) is explicitly carried by the new raster.
        assert!(s.set_layer_visible(red, false));
        assert_eq!(middle(&s.canvas_thumbnail(32).unwrap()), expected);
        assert_eq!(middle(&s.time_lapse_frame(32).unwrap()), if private { [0, 0, 255, 255] } else { expected });
        let dir = folder("selection-copy-privacy");
        s.save(text(&dir)).unwrap();
        let png = std::fs::read(dir.join("thumbnail.png")).unwrap();
        let (w, h, rgba) = crate::brush_files::thumbnail_pixels(&png).unwrap();
        let at = ((h / 2 * w + w / 2) * 4) as usize;
        assert_eq!(&rgba[at..at + 3], if private { &[0, 0, 255] } else { &[255, 0, 0] });
        drop(s);
        let reopened = opened(&dir, &gpu);
        assert_eq!(marker(&reopened, copy), private);
        assert_eq!(middle(&reopened.time_lapse_frame(32).unwrap()), if private { [0, 0, 255, 255] } else { expected });
        drop(reopened);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(gpu.errors(), 0);
    }
}

#[test]
fn mixed_private_public_merges_refuse_before_pixels_history_or_selection_change() {
    let gpu = Gpu::headless().expect("actual native GPU required");
    for (bottom_private, top_private) in [(false, true), (true, false)] {
        let s = new_canvas(&gpu, 32, 32);
        let bottom = picture(&s, [0, 0, 255, 255], bottom_private);
        let top = picture(&s, [255, 0, 0, 128], top_private);
        assert_ne!(bottom, top);
        let public = s.time_lapse_frame(32).unwrap();
        let full = s.canvas_thumbnail(32).unwrap();
        assert_ne!(public.rgba, full.rgba);
        let before = snapshot(&s);
        assert!(!s.layers().iter().find(|l| l.id == top).unwrap().can_merge);
        assert!(!s.merge_down(top));
        assert!(!s.merge_between(top, bottom));
        assert_eq!(snapshot(&s), before);
        assert!(s.pick_layer(bottom));
        let picked = snapshot(&s);
        assert!(!s.merge_picked());
        assert_eq!(snapshot(&s), picked);
        assert_eq!(s.time_lapse_frame(32).unwrap(), public);
        assert_eq!(s.canvas_thumbnail(32).unwrap(), full);
        assert!(s.select_layer(top));
        let group = s.combine_down(top).unwrap();
        assert!(s.select_layer(group));
        let grouped_public = s.time_lapse_frame(32).unwrap();
        let grouped = snapshot(&s);
        let options = s.layer_options(group);
        assert!(options.iter().any(|o| o.option == LayerOption::Flatten && !o.enabled));
        assert!(options.iter().any(|o| o.option == LayerOption::Ungroup && o.enabled));
        assert!(s.flatten_group(group).is_none());
        assert!(!s.merge_down(group));
        assert!(!s.merge_picked());
        assert_eq!(snapshot(&s), grouped);
        assert_eq!(s.time_lapse_frame(32).unwrap(), grouped_public);
    }
}

#[test]
fn private_only_raster_merge_and_flatten_stay_private_in_real_frames_and_saved_preview() {
    let gpu = Gpu::headless().expect("actual native GPU required");
    let s = new_canvas(&gpu, 32, 32);
    let public = picture(&s, [0, 0, 255, 255], false);
    let a = picture(&s, [255, 0, 0, 255], true);
    let b = picture(&s, [0, 255, 0, 255], true);
    let public_frame = s.time_lapse_frame(32).unwrap();
    let visible_frame = s.canvas_thumbnail(32).unwrap();
    assert_eq!(middle(&public_frame), [0, 0, 255, 255]);
    assert_eq!(middle(&visible_frame), [0, 255, 0, 255]);
    let check = |id| {
        assert!(marker(&s, id));
        assert!(!marker(&s, public));
        assert_eq!(s.time_lapse_frame(32).unwrap(), public_frame);
        assert_eq!(s.canvas_thumbnail(32).unwrap(), visible_frame);
    };
    assert!(s.merge_down(b));
    check(a);
    assert!(s.undo().is_some());
    check(b);
    assert!(s.redo().is_some());
    check(a);
    assert!(s.undo().is_some());
    check(b);
    // The chosen merge route has the same exact privacy policy and public readback.
    assert!(s.select_layer(b));
    assert!(s.pick_layer(a));
    assert!(s.merge_picked());
    check(a);
    assert!(s.undo().is_some());
    check(b);
    assert!(s.select_layer(b));
    let group = s.combine_down(b).unwrap();
    assert!(s.select_layer(group));
    let flattened = s.flatten_group(group).unwrap();
    check(flattened);
    assert!(s.undo().is_some());
    check(b);
    assert!(s.redo().is_some());
    check(flattened);

    let dir = std::env::temp_dir().join(format!(
        "menrva-private-merge-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    s.save(dir.to_string_lossy().into_owned()).unwrap();
    let png = std::fs::read(dir.join("thumbnail.png")).unwrap();
    let (w, h, rgba) = crate::brush_files::thumbnail_pixels(&png).unwrap();
    let at = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(&rgba[at..at + 3], &[0, 0, 255]);
    let restored = opened(&dir, &gpu);
    assert!(marker(&restored, flattened));
    assert_eq!(restored.time_lapse_frame(32).unwrap(), public_frame);
    assert_eq!(restored.canvas_thumbnail(32).unwrap(), visible_frame);
    drop(restored);
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn private_mask_cannot_be_baked_into_public_layer_but_private_owner_can_apply_its_mask() {
    let gpu = Gpu::headless().expect("actual native GPU required");
    let s = new_canvas(&gpu, 32, 32);
    let owner = picture(&s, [255, 0, 0, 255], false);
    let mask = s.add_mask(owner).unwrap();
    assert!(s.shared.lock().doc.set_private(LayerId(mask), true));
    let before = snapshot(&s);
    assert!(s.layer_options(owner).iter().any(|o| o.option == LayerOption::MergeMask && !o.enabled));
    assert!(!s.merge_mask(owner));
    assert!(!s.merge_between(mask, owner));
    assert_eq!(snapshot(&s), before);
    // A mask on a private owner can never show separately in public output.
    {
        let mut st = s.shared.lock();
        assert!(st.doc.set_private(LayerId(mask), false));
        assert!(st.doc.set_private(LayerId(owner), true));
    }
    let hidden = s.time_lapse_frame(32).unwrap();
    let seen = s.canvas_thumbnail(32).unwrap();
    assert_ne!(hidden.rgba, seen.rgba);
    assert!(s.merge_mask(owner));
    assert!(marker(&s, owner));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert_eq!(s.canvas_thumbnail(32).unwrap(), seen);
    assert!(s.undo().is_some());
    assert!(marker(&s, owner));
    assert!(s.layers().iter().any(|l| l.id == mask));
    assert!(s.redo().is_some());
    assert!(marker(&s, owner));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
}

#[test]
fn legacy_private_group_move_and_ungroup_keep_actual_public_preview_and_undo_ownership() {
    let gpu = Gpu::headless().expect("actual native GPU required");
    let s = new_canvas(&gpu, 32, 32);
    let public = picture(&s, [0, 0, 255, 255], false);
    let a = picture(&s, [255, 0, 0, 255], false);
    let b = picture(&s, [0, 255, 0, 255], false);
    let outer = s.combine_down(b).unwrap();
    let inner = s.combine_down(b).unwrap();
    let mask = s.add_mask(b).unwrap();
    assert!(s.shared.lock().doc.set_private(LayerId(outer), true)); // legacy valid document
    let hidden = s.time_lapse_frame(32).unwrap();
    let seen = s.canvas_thumbnail(32).unwrap();
    assert_eq!(middle(&hidden), [0, 0, 255, 255]);
    assert_eq!(middle(&seen), [0, 255, 0, 255]);
    assert!(!marker(&s, a) && !marker(&s, b) && !marker(&s, inner));
    let parent = |id| s.layers().iter().find(|l| l.id == id).unwrap().parent;

    // Numeric move out and undo/redo, including the attached mask.
    assert!(s.move_layer(b, u32::MAX));
    assert!(marker(&s, b) && parent(b).is_none());
    assert_eq!(parent(mask), Some(b));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert!(s.undo().is_some());
    assert!(!marker(&s, b) && parent(b) == Some(inner));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert!(s.redo().is_some());
    assert!(marker(&s, b) && parent(b).is_none());
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert!(s.undo().is_some());

    // Removing a legacy private group transfers exclusion to the direct nested group,
    // then to its own paint roots when it too is ungrouped.
    assert!(s.ungroup(outer));
    assert!(marker(&s, inner) && parent(inner).is_none());
    assert!(!marker(&s, a) && !marker(&s, b));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert!(s.undo().is_some());
    assert!(marker(&s, outer) && !marker(&s, inner));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert!(s.redo().is_some());
    assert!(marker(&s, inner));
    assert!(s.ungroup(inner));
    assert!(marker(&s, a) && marker(&s, b));
    assert!(parent(a).is_none() && parent(b).is_none());
    assert_eq!(parent(mask), Some(b));
    assert!(!marker(&s, mask) && !marker(&s, public));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert_eq!(s.canvas_thumbnail(32).unwrap(), seen);
    assert!(s.undo().is_some());
    assert!(marker(&s, inner) && !marker(&s, b));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert!(s.redo().is_some());
    assert!(marker(&s, b));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);

    let dir = std::env::temp_dir().join(format!(
        "menrva-private-reparent-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    s.save(dir.to_string_lossy().into_owned()).unwrap();
    let png = std::fs::read(dir.join("thumbnail.png")).unwrap();
    let (w, h, rgba) = crate::brush_files::thumbnail_pixels(&png).unwrap();
    let at = ((h / 2 * w + w / 2) * 4) as usize;
    assert_eq!(&rgba[at..at + 3], &[0, 0, 255]);
    let restored = opened(&dir, &gpu);
    assert!(marker(&restored, a) && marker(&restored, b));
    assert_eq!(restored.time_lapse_frame(32).unwrap(), hidden);
    assert_eq!(restored.canvas_thumbnail(32).unwrap(), seen);
    drop(restored);
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn private_group_refuses_cross_domain_public_reparent_but_detached_private_copy_is_safe() {
    use crate::layer_bundle::LayerDrop;
    let gpu = Gpu::headless().expect("actual native GPU required");
    let s = new_canvas(&gpu, 32, 32);
    let public = picture(&s, [0, 0, 255, 255], false);
    let a = picture(&s, [255, 0, 0, 255], false);
    let b = picture(&s, [0, 255, 0, 255], false);
    let group = s.combine_down(b).unwrap();
    assert!(s.shared.lock().doc.set_private(LayerId(group), true));
    let hidden = s.time_lapse_frame(32).unwrap();

    assert!(s.select_layer(public));
    let before = snapshot(&s);
    assert!(!s.drop_row(public, RowDrop::Onto { target: group }));
    assert!(!s.move_layer(public, 0));
    assert!(!s.move_chosen(0));
    assert_eq!(snapshot(&s), before);
    let public_bundle = s.lift_layers(public).unwrap();
    assert!(s.drop_layers(public_bundle, LayerDrop::Row { place: RowDrop::Onto { target: group } }).is_none());
    assert_eq!(snapshot(&s), before);

    assert!(s.select_layer(b));
    assert!(s.pick_layer(public));
    let selected = snapshot(&s);
    assert_eq!(s.group_picked(), 0);
    assert!(!s.duplicate_picked());
    assert_eq!(snapshot(&s), selected);

    // A row drop explicitly out of the private group is an organizational edit, not make-public.
    assert!(s.select_layer(b));
    assert!(s.drop_row(b, RowDrop::Above { target: group }));
    assert!(marker(&s, b) && !marker(&s, a));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);
    assert!(s.undo().is_some());
    assert!(!marker(&s, b));
    assert_eq!(s.time_lapse_frame(32).unwrap(), hidden);

    let source = snapshot(&s);
    let bundle = s.lift_layers(b).unwrap();
    assert_eq!(snapshot(&s), source);
    let other = new_canvas(&gpu, 32, 32);
    picture(&other, [0, 0, 255, 255], false);
    let original = other.time_lapse_frame(32).unwrap();
    let pasted = other.drop_layers(bundle, LayerDrop::Top).unwrap();
    assert!(marker(&other, pasted));
    assert_eq!(other.time_lapse_frame(32).unwrap(), original);
    assert_eq!(middle(&other.canvas_thumbnail(32).unwrap()), [0, 255, 0, 255]);
    assert!(other.undo().is_some());
    assert_eq!(other.time_lapse_frame(32).unwrap(), original);
    assert_eq!(other.canvas_thumbnail(32).unwrap(), original);
    assert!(other.redo().is_some());
    assert!(marker(&other, pasted));
    assert_eq!(other.time_lapse_frame(32).unwrap(), original);
    assert_eq!(snapshot(&s), source);
}

// Native editable packages retain explicit private ownership at every structural row.
// This is not a redacted package: the user's editor gets every raw layer and mask, while
// the Gallery/Quick Look/public time-lapse composite continues to omit the marked inputs.
fn named_shape(doc: &Document) -> Vec<(String, LayerKind, Option<String>, bool, bool)> {
    doc.layers()
        .iter()
        .map(|l| {
            (
                l.name.clone(),
                l.kind,
                l.parent.and_then(|id| doc.layer(id)).map(|p| p.name.clone()),
                l.private,
                l.collapsed,
            )
        })
        .collect()
}

fn named_pixels(doc: &Document, pixels: &[(LayerId, Vec<u8>)]) -> std::collections::BTreeMap<String, Vec<u8>> {
    pixels.iter().map(|(id, px)| (doc.layer(*id).unwrap().name.clone(), px.clone())).collect()
}

fn check_public_blue_png(png: &[u8]) {
    let (w, h, rgba) = crate::brush_files::thumbnail_pixels(png).unwrap();
    assert!(w > 0 && h > 0);
    assert!(
        rgba.as_chunks::<4>().0.iter().all(|px| *px == [0, 0, 255, 255]),
        "the real public thumbnail must contain only the public blue fallback"
    );
}

fn black_top_of_mask(s: &CanvasSession, mask: u64) {
    s.set_color(0.0, 0.0, 0.0);
    s.select_shape(false, 0.0, 0.0, 32.0, 8.0, crate::SelectionJoin::Add);
    assert!(s.fill_layer(mask));
    s.select_none();
}

struct PackagePrivacyFolder(std::path::PathBuf);
impl PackagePrivacyFolder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("menrva-native-privacy-{}", crate::gallery::fresh_name()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for PackagePrivacyFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_private_group_package_reopen_and_history_keep_filtered_and_editable_pictures() {
    use crate::history_size_tests::{show, text};
    let gpu = Gpu::headless().expect("actual native GPU required");
    let folder = PackagePrivacyFolder::new();
    let s = new_canvas(&gpu, 32, 32);
    let public = picture(&s, [0, 0, 255, 255], false);
    let a = s
        .insert_image(
            ThumbnailImage {
                width: 32,
                height: 32,
                rgba: (0..32 * 32).flat_map(|i| [160 + (i % 32) as u8, (i / 32) as u8, 0, 255]).collect(),
            },
            false,
        )
        .unwrap();
    let b = s
        .insert_image(
            ThumbnailImage {
                width: 32,
                height: 32,
                rgba: (0..32 * 32).flat_map(|i| [0, 230 + (i % 16) as u8, (i / 32) as u8, 255]).collect(),
            },
            false,
        )
        .unwrap();
    let outer = s.combine_down(b).unwrap();
    let inner = s.combine_down(b).unwrap();
    assert_ne!(outer, inner);
    let mask = s.add_mask(b).unwrap();
    black_top_of_mask(&s, mask);
    for (id, name) in [
        (public, "Public fallback"),
        (a, "Editable first"),
        (b, "Editable second"),
        (outer, "Private outer"),
        (inner, "Ordinary inner"),
    ] {
        assert!(s.rename_layer(id, name.into()));
    }
    assert!(s.set_group_collapsed(outer, true));
    // These are valid retained/legacy explicit markers, not a blanket conversion of
    // every descendant to private. The unused public child markers remain false.
    {
        let mut st = s.shared.lock();
        assert!(st.doc.set_private(LayerId(outer), true));
        assert!(st.doc.set_private(LayerId(mask), true));
    }
    let baseline = snapshot(&s);
    let shape = named_shape(&baseline.doc);
    let pixels = named_pixels(&baseline.doc, &baseline.pixels);
    let mask_pixels = &pixels["Layer Mask"];
    assert!(mask_pixels.as_chunks::<4>().0.contains(&[0, 0, 0, 255]));
    assert!(mask_pixels.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
    let hidden = s.time_lapse_frame(32).unwrap();
    let visible = s.canvas_thumbnail(32).unwrap();
    assert_eq!(middle(&hidden), [0, 0, 255, 255]);
    assert_ne!(visible.rgba, hidden.rgba);
    assert!(!marker(&s, a) && !marker(&s, b) && !marker(&s, inner));

    let package = folder.0.join("editable.procreate");
    s.export_package(text(&package), 71, None).unwrap();
    let bytes = std::fs::read(&package).unwrap();
    let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
    check_public_blue_png(&zip.read("QuickLook/Thumbnail.png").unwrap());
    let raw = menrva_engine::native::read(&bytes).unwrap();
    assert_eq!(named_shape(&raw.document), shape);
    assert_eq!(named_pixels(&raw.document, &raw.pixels), pixels);
    drop(raw);
    drop(zip);
    drop(bytes);

    let imported = CanvasSession::open_package(text(&package)).unwrap();
    show(&imported, &gpu);
    assert!(imported.undo().is_none(), "the editable interchange package deliberately has no local undo history");
    let check = |session: &CanvasSession| {
        let actual = snapshot(session);
        assert_eq!(named_shape(&actual.doc), shape);
        assert_eq!(named_pixels(&actual.doc, &actual.pixels), pixels);
        assert_eq!(session.time_lapse_frame(32).unwrap(), hidden);
    };
    check(&imported);
    assert_eq!(imported.canvas_thumbnail(32).unwrap(), visible);
    let leaf = imported.layers().iter().find(|l| l.name == "Editable second").unwrap().id;
    assert!(imported.set_layer_visible(leaf, false));
    check(&imported);
    let editor_without_leaf = imported.canvas_thumbnail(32).unwrap();
    assert_ne!(editor_without_leaf, visible, "ordinary child visibility must still be editable");

    // Local Gallery save/reopen *does* preserve new local undo/redo. Hide then restore
    // the raw child without ever exposing the marked group's pixels in public output.
    let kept = folder.0.join("gallery");
    imported.save(text(&kept)).unwrap();
    check_public_blue_png(&std::fs::read(kept.join("thumbnail.png")).unwrap());
    drop(imported);
    let restored = opened(&kept, &gpu);
    check(&restored);
    assert_eq!(restored.canvas_thumbnail(32).unwrap(), editor_without_leaf);
    assert!(restored.undo().is_some(), "new local visibility history survives the actual save");
    check(&restored);
    assert_eq!(restored.canvas_thumbnail(32).unwrap(), visible);
    assert!(restored.redo().is_some());
    check(&restored);
    assert_eq!(restored.canvas_thumbnail(32).unwrap(), editor_without_leaf);
    restored.save(text(&kept)).unwrap();
    check_public_blue_png(&std::fs::read(kept.join("thumbnail.png")).unwrap());
    assert_eq!(gpu.errors(), 0);
}

#[test]
fn native_private_mask_on_public_paint_keeps_distinct_filtered_and_raw_mask_semantics() {
    use crate::history_size_tests::{show, text};
    let gpu = Gpu::headless().expect("actual native GPU required");
    let folder = PackagePrivacyFolder::new();
    let s = new_canvas(&gpu, 32, 32);
    let base = picture(&s, [0, 0, 255, 255], false);
    let owner = picture(&s, [255, 0, 0, 255], false);
    assert!(s.rename_layer(base, "Public base".into()));
    assert!(s.rename_layer(owner, "Public paint".into()));
    let mask = s.add_mask(owner).unwrap();
    black_top_of_mask(&s, mask);
    assert!(s.shared.lock().doc.set_private(LayerId(mask), true));
    let raw = snapshot(&s);
    let shape = named_shape(&raw.doc);
    let pixels = named_pixels(&raw.doc, &raw.pixels);
    let editor = s.canvas_thumbnail(32).unwrap();
    let public = s.time_lapse_frame(32).unwrap();
    let at = ((4 * 32 + 16) * 4) as usize;
    assert_eq!(&editor.rgba[at..at + 4], &[0, 0, 255, 255]);
    assert_eq!(&public.rgba[at..at + 4], &[255, 0, 0, 255], "public preview omits the mask's effect");
    let path = folder.0.join("mask.procreate");
    s.export_package(text(&path), 73, None).unwrap();
    let imported = CanvasSession::open_package(text(&path)).unwrap();
    show(&imported, &gpu);
    let raw = snapshot(&imported);
    assert_eq!(named_shape(&raw.doc), shape);
    assert_eq!(named_pixels(&raw.doc, &raw.pixels), pixels);
    assert_eq!(imported.time_lapse_frame(32).unwrap(), public);
    assert_eq!(imported.canvas_thumbnail(32).unwrap(), editor);
    let owner = imported.layers().iter().find(|l| l.name == "Public paint").unwrap().id;
    assert!(!marker(&imported, owner));
    assert!(!imported.merge_mask(owner), "native round trip cannot bypass the mixed-private destructive guard");
    assert_eq!(gpu.errors(), 0);
}
