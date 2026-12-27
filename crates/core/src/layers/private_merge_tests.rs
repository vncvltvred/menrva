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

    let dir = std::env::temp_dir().join(format!("menrva-private-merge-{}-{}",
        std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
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

    let dir = std::env::temp_dir().join(format!("menrva-private-reparent-{}-{}",
        std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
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
