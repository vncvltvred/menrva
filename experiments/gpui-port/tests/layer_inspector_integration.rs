//! Public cross-module pure integration contracts. Recorder sources publish
//! independent read metadata and record typed calls; they do NOT implement
//! layer changes, history, compositing, topology mutations or GPU state.
//! Real core/history/native tests remain separate feature-qualified gates.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use menrva_gpui_experiment::{
    layer_inspector_view as view, layer_property_editor as property, layer_reorder_view as reorder,
    layers_panel as artwork, model_layers_panel as model,
};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

fn row(id: u64, kind: artwork::Kind, parent: Option<u64>, depth: u32) -> artwork::LayerRow {
    artwork::LayerRow {
        id,
        name: "Duplicate layer".into(),
        kind,
        parent,
        depth,
        collapsed: false,
        current: id == 1,
        picked: false,
        visible: true,
        soloed_out: false,
        locked: false,
        opacity: 0.42,
        blend: 19,
        alpha_lock: false,
        clipped: false,
        can_clip: kind == artwork::Kind::Paint,
        reference: false,
        assisted: false,
        private: false,
        text: false,
        plugin_kind: None,
        filter: None,
        label: None,
    }
}

fn rows() -> Vec<artwork::LayerRow> {
    // Actual core's top-first layout; the mask is immediately above its
    // paint owner. Every row deliberately has the same display name.
    vec![
        row(8, artwork::Kind::Group, None, 0),
        row(7, artwork::Kind::Group, Some(8), 1),
        row(6, artwork::Kind::Mask, Some(5), 2),
        row(5, artwork::Kind::Paint, Some(7), 2),
        row(4, artwork::Kind::Paint, Some(8), 1),
        row(3, artwork::Kind::Paint, None, 0),
        row(2, artwork::Kind::Paint, None, 0),
        row(1, artwork::Kind::Paint, None, 0),
    ]
}

fn blends() -> Vec<artwork::BlendChoice> {
    // IDs deliberately are not positional indices and order is not numeric.
    vec![
        artwork::BlendChoice { id: 7, label: "Normal".into() },
        artwork::BlendChoice { id: 19, label: "Screen".into() },
        artwork::BlendChoice { id: 13, label: "Multiply".into() },
    ]
}

struct ArtworkRecorder {
    supplied: Mutex<artwork::ReadState>,
    calls: Mutex<Vec<artwork::CoreCall>>,
    refuse: Mutex<Option<artwork::Disabled>>,
}

impl ArtworkRecorder {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            supplied: Mutex::new(artwork::ReadState {
                revision: 9,
                model: false,
                rows: rows(),
                modes: blends(),
                solo: None,
                background_visible: true,
                can_add: true,
                can_undo: true,
                can_redo: true,
            }),
            calls: Mutex::new(Vec::new()),
            refuse: Mutex::new(None),
        })
    }

    /// Explicit external observation. Never called as a result of apply;
    /// tests must publish a new fixture independently like a new core read.
    fn publish(&self, change: impl FnOnce(&mut artwork::ReadState)) {
        change(&mut self.supplied.lock().unwrap());
    }
}

impl artwork::LayerSource for ArtworkRecorder {
    fn read_layers(&self) -> Result<artwork::ReadState, artwork::Disabled> {
        Ok(self.supplied.lock().unwrap().clone())
    }
    fn apply(&self, call: artwork::CoreCall) -> Result<(), artwork::Disabled> {
        self.calls.lock().unwrap().push(call);
        self.refuse.lock().unwrap().map_or(Ok(()), Err)
    }
}

struct ModelRecorder {
    supplied: Mutex<model::ReadModel>,
    calls: Mutex<Vec<model::ModelCall>>,
}

impl ModelRecorder {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            supplied: Mutex::new(model::ReadModel {
                revision: 9,
                scope: model::Scope { part: 0, channel: model::Channel::Color },
                parts: vec![
                    model::Part { name: "Same material".into(), hidden: false, locked: false },
                    model::Part { name: "Same material".into(), hidden: false, locked: false },
                ],
                meshes: vec![
                    model::Mesh { name: "Twin".into(), part: 0, hidden: false, locked: false },
                    model::Mesh { name: "Twin".into(), part: 0, hidden: false, locked: false },
                    model::Mesh { name: "Twin".into(), part: 1, hidden: false, locked: false },
                ],
                active_meshes: vec![0],
                layers: rows(),
                blends: blends(),
                solo: None,
                tile_chosen: false,
                flat: false,
                placing: false,
                can_add: true,
                can_undo: true,
                can_redo: true,
            }),
            calls: Mutex::new(Vec::new()),
        })
    }
    fn publish(&self, change: impl FnOnce(&mut model::ReadModel)) {
        change(&mut self.supplied.lock().unwrap());
    }
}

impl model::ModelSource for ModelRecorder {
    fn read_model(&self) -> Result<model::ReadModel, model::Refusal> {
        Ok(self.supplied.lock().unwrap().clone())
    }
    fn apply_model(&self, call: model::ModelCall) -> Result<(), model::Refusal> {
        self.calls.lock().unwrap().push(call);
        // Void operations deliberately do NOT update readback: verify that
        // the model inspector reports Uncertain, not a made-up effect.
        Ok(())
    }
}

fn flat_key(snap: &artwork::Snapshot, id: u64) -> artwork::RowKey {
    snap.rows().find(|row| row.key.layer() == id).unwrap().key
}

fn model_key(snap: &model::Snapshot, id: u64) -> model::RowKey {
    let owner = snap.materials().find(|m| m.active).unwrap().key;
    snap.rows(owner).unwrap().find(|row| row.key.layer() == id).unwrap().key
}

fn block<'a>(blocks: &'a [view::Block], suffix: &str) -> &'a view::Block {
    for row in blocks {
        if row.id.ends_with(suffix) {
            return row;
        }
        if let Some(found) = find_block(&row.children, suffix) {
            return found;
        }
    }
    panic!("missing semantic block with suffix {suffix}")
}
fn find_block<'a>(blocks: &'a [view::Block], suffix: &str) -> Option<&'a view::Block> {
    blocks.iter().find_map(|row| if row.id.ends_with(suffix) { Some(row) } else { find_block(&row.children, suffix) })
}
fn find_block_mut<'a>(blocks: &'a mut [view::Block], suffix: &str) -> Option<&'a mut view::Block> {
    blocks
        .iter_mut()
        .find_map(|row| if row.id.ends_with(suffix) { Some(row) } else { find_block_mut(&mut row.children, suffix) })
}
fn action<'a>(plan: &'a mut view::ViewPlan, owner: &str, suffix: &str) -> &'a mut view::Control {
    find_block_mut(&mut plan.blocks, owner).unwrap().controls.iter_mut().find(|c| c.id.ends_with(suffix)).unwrap()
}
fn all_ids(blocks: &[view::Block], ids: &mut HashSet<String>) {
    for row in blocks {
        assert!(ids.insert(row.id.clone()));
        for control in &row.controls {
            assert!(ids.insert(control.id.clone()));
        }
        all_ids(&row.children, ids);
    }
}
fn collect_rows<'a>(blocks: &'a [view::Block], out: &mut Vec<&'a view::Block>) {
    for row in blocks {
        if row.kind == view::BlockKind::Row {
            out.push(row);
        }
        collect_rows(&row.children, out);
    }
}

fn bounds() -> property::TrackBounds {
    property::TrackBounds { left: 10.0, top: 20.0, width: 200.0, height: 44.0 }
}

fn layout<'s>(tree: &reorder::Tree<'s>) -> reorder::Layout<'s> {
    let rows = tree
        .rows()
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let top = 10.0 + index as f32 * 44.0;
            reorder::LaidRow {
                key: row.key,
                rect: reorder::Rect { left: 10.0 + row.depth as f32 * 12.0, top, right: 240.0, bottom: top + 40.0 },
            }
        })
        .collect();
    reorder::Layout::new(tree, 3, reorder::Rect { left: 0.0, top: 0.0, right: 260.0, bottom: 440.0 }, rows).unwrap()
}

#[test]
fn flat_view_and_property_use_real_metadata_exact_scope_and_one_admission() {
    let source = ArtworkRecorder::new();
    let mut owner = artwork::Inspector::new(&source).unwrap();
    let snapshot = owner.refresh(artwork::Context::Ready).unwrap();
    let selected = flat_key(snapshot, 1);
    let mask = flat_key(snapshot, 6);
    let paint = flat_key(snapshot, 5);
    assert_eq!(snapshot.rows().map(|row| row.key.layer()).collect::<Vec<_>>(), [8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(snapshot.rows().find(|r| r.key == mask).unwrap().parent, artwork::Parent::MaskOwner(paint));
    let mut list = view::artwork_view("main-dock", view::Geometry::new(300.0), snapshot);
    let mut alias = view::artwork_view("second-mount", view::Geometry::new(300.0), snapshot);
    let props = property::artwork("main-dock", snapshot).unwrap();
    assert_eq!(props.target, property::Target::Artwork { key: selected, generation: snapshot.key() });
    assert_eq!(props.opacity, 0.42);
    assert_eq!(props.blend.as_deref(), Some("Screen"));
    assert_eq!(props.blend_choices.iter().map(|c| c.id).collect::<Vec<_>>(), [7, 19, 13]);
    let id = selected.element_id();
    assert_eq!(property::suppress_inline_properties(&mut list, props.target), 5);
    assert_eq!(property::suppress_inline_properties(&mut list, props.target), 0);
    assert!(block(&list.blocks, &id).controls.iter().all(|control| {
        !["-rename", "-opacity-up", "-opacity-down", "-blend-prev", "-blend-next"]
            .iter()
            .any(|suffix| control.id.ends_with(suffix))
    }));
    assert!(block(&list.blocks, &id).badges.contains(&"Current"));
    assert!(block(&list.blocks, &paint.element_id()).details.contains("42% · Screen"));
    let mut ids = HashSet::new();
    all_ids(&list.blocks, &mut ids);
    all_ids(&alias.blocks, &mut ids); // two independently named mounts do not collide
    let view::Ticket::Artwork(stale) = action(&mut alias, &id, "-visibility").take().unwrap() else {
        panic!("wrong route")
    };
    props.handle.begin_opacity(bounds(), 110.0, 42.0).unwrap();
    assert!(source.calls.lock().unwrap().is_empty()); // no preview actuated anything
    let view::Ticket::Artwork(ticket) = props.handle.release_opacity(bounds(), 160.0, 42.0).unwrap() else {
        panic!("wrong route")
    };
    assert_eq!(owner.execute(ticket, artwork::Context::Ready), artwork::Outcome::Applied);
    assert_eq!(owner.execute(stale, artwork::Context::Ready), artwork::Outcome::Refused(artwork::Disabled::Stale));
    assert_eq!(props.handle.choose_blend(13).err(), Some(property::Refusal::AlreadySubmitted));
    assert_eq!(source.calls.lock().unwrap().as_slice(), &[artwork::CoreCall::Opacity(1, 0.75)]);
    // Recorder did not fabricate new source opacity after call.
    let old = owner.refresh(artwork::Context::Ready).unwrap();
    assert_eq!(property::artwork("main-dock", old).unwrap().opacity, 0.42);
    // An independent source publication, not the recorder's fake mutation.
    source.publish(|source| {
        source.revision += 1;
        source.rows.last_mut().unwrap().opacity = 0.75;
    });
    let next = owner.refresh(artwork::Context::Ready).unwrap();
    assert_eq!(property::artwork("main-dock", next).unwrap().opacity, 0.75);
    assert!(!props.follow_artwork(next));
}

#[test]
fn actual_group_mask_hidden_picked_scope_and_lock_remain_refused_across_views() {
    let source = ArtworkRecorder::new();
    let mut owner = artwork::Inspector::new(&source).unwrap();
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let hidden = flat_key(snap, 5);
    let root = flat_key(snap, 1);
    let mask = flat_key(snap, 6);
    source.publish(|value| {
        value.rows[0].collapsed = true;
        value.rows[3].picked = true; // actual hidden picked layer; presentation omits it
        value.rows[5].locked = true;
    });
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    assert_eq!(snap.rows().map(|row| row.key.layer()).collect::<Vec<_>>(), [8, 3, 2, 1]);
    assert_eq!(snap.row_request(hidden, artwork::RowAction::Select).err(), Some(artwork::Disabled::HiddenByGroup));
    assert_eq!(snap.row_request(mask, artwork::RowAction::Select).err(), Some(artwork::Disabled::HiddenByGroup));
    let list = view::artwork_view("dock", view::Geometry::new(300.0), snap);
    assert!(find_block(&list.blocks, &hidden.element_id()).is_none());
    assert!(block(&list.blocks, &flat_key(snap, 3).element_id()).badges.contains(&"Locked"));
    let tree = reorder::Tree::new(reorder::Snapshot::Artwork(snap)).unwrap();
    assert_eq!(
        reorder::CapturedDrag::begin_keyboard(tree, reorder::RowKey::Artwork(root), 9).err(),
        Some(reorder::Refusal::MultipleOrHiddenSelection)
    );
    // Actual current becomes hidden in the collapsed group; no substitute
    // property target is fabricated from the remaining visible stack.
    source.publish(|val| {
        val.rows.last_mut().unwrap().current = false;
        val.rows[3].current = true;
        val.rows[3].picked = false;
    });
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    assert_eq!(property::artwork("dock", snap).err(), Some(property::Refusal::NoCurrentRow));
    assert!(source.calls.lock().unwrap().is_empty());
}

#[test]
fn current_mask_lock_busy_and_text_cancellation_remain_actual_disabled_admission() {
    let source = ArtworkRecorder::new();
    source.publish(|value| {
        value.rows.last_mut().unwrap().current = false;
        value.rows[2].current = true;
        value.rows[2].locked = true;
    });
    let mut owner = artwork::Inspector::new(&source).unwrap();
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let mask = flat_key(snap, 6);
    let props = property::artwork("dock", snap).unwrap();
    assert_eq!(
        props.opacity_disabled,
        Some(property::Refusal::Admission(view::Disabled::Artwork(artwork::Disabled::WrongKind)))
    );
    assert_eq!(
        props.rename_disabled,
        Some(property::Refusal::Admission(view::Disabled::Artwork(artwork::Disabled::Locked)))
    );
    assert_eq!(
        property::ArtworkRename::begin(snap, mask).err(),
        Some(property::Refusal::Admission(view::Disabled::Artwork(artwork::Disabled::Locked)))
    );
    let tree = reorder::Tree::new(reorder::Snapshot::Artwork(snap)).unwrap();
    assert_eq!(
        reorder::CapturedDrag::begin_keyboard(tree, reorder::RowKey::Artwork(mask), 7).err(),
        Some(reorder::Refusal::MaskSource)
    );
    source.publish(|value| value.rows[2].locked = false);
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let lease = property::ArtworkRename::begin(snap, mask).unwrap();
    assert_eq!(lease.initial(), "Duplicate layer");
    lease.cancel();
    assert!(source.calls.lock().unwrap().is_empty());
    let busy = owner.refresh(artwork::Context::Busy).unwrap();
    let props = property::artwork("dock", busy).unwrap();
    let mut list = view::artwork_view("dock", view::Geometry::new(280.0), busy);
    assert_eq!(
        props.handle.step(1).err(),
        Some(property::Refusal::Admission(view::Disabled::Artwork(artwork::Disabled::Busy)))
    );
    let current = action(&mut list, &mask.element_id(), "-visibility");
    assert_eq!(current.disabled, Some(view::Disabled::Artwork(artwork::Disabled::Busy)));
    assert!(current.take().is_none());
    assert!(source.calls.lock().unwrap().is_empty());
}

#[test]
fn original_flat_rename_stamp_and_foreign_owner_cannot_be_rebuilt_from_current_name() {
    let source = ArtworkRecorder::new();
    let mut first = artwork::Inspector::new(&source).unwrap();
    let mut other = artwork::Inspector::new(&source).unwrap();
    let snap = first.refresh(artwork::Context::Ready).unwrap();
    let key = flat_key(snap, 1);
    let lease = property::ArtworkRename::begin(snap, key).unwrap();
    let before = property::artwork("dock", snap).unwrap();
    let other_snap = other.refresh(artwork::Context::Ready).unwrap();
    assert_ne!(flat_key(other_snap, 1), key);
    let view::Ticket::Artwork(foreign) = before.handle.choose_blend(13).unwrap() else { panic!("wrong route") };
    assert_eq!(other.execute(foreign, artwork::Context::Ready), artwork::Outcome::Refused(artwork::Disabled::Stale));
    first.invalidate();
    let next = first.refresh(artwork::Context::Ready).unwrap();
    assert_eq!(flat_key(next, 1), key); // real layer identity survives, epoch does not
    assert_eq!(lease.commit(next, "New text").err(), Some(property::Refusal::Stale));
    let lease = property::ArtworkRename::begin(next, key).unwrap();
    let view::Ticket::Artwork(ticket) = lease.commit(next, "  Final name  ").unwrap() else { panic!("wrong route") };
    source.publish(|state| state.rows.last_mut().unwrap().name = "External name".into());
    assert_eq!(first.execute(ticket, artwork::Context::Ready), artwork::Outcome::Refused(artwork::Disabled::Stale));
    assert!(source.calls.lock().unwrap().is_empty());
}

#[test]
fn reorder_and_history_remain_host_required_with_original_row_scope_and_no_recorded_move() {
    let source = ArtworkRecorder::new();
    let mut owner = artwork::Inspector::new(&source).unwrap();
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    for action in [artwork::PanelAction::Undo, artwork::PanelAction::Redo] {
        assert_eq!(
            snap.panel_request(action).err(),
            Some(artwork::Disabled::HostRequired(artwork::HostRoute::History))
        );
    }
    let from = flat_key(snap, 2);
    let into = flat_key(snap, 7);
    let tree = reorder::Tree::new(reorder::Snapshot::Artwork(snap)).unwrap();
    let layout = layout(&tree);
    let mut drag = reorder::CapturedDrag::begin_keyboard(tree, reorder::RowKey::Artwork(from), 17).unwrap();
    let placement = reorder::Position::OntoGroup(reorder::RowKey::Artwork(into));
    let marker = drag.keyboard_target(17, reorder::Snapshot::Artwork(snap), &layout, placement).unwrap();
    assert!(marker.text.contains("Structural reorder host required"));
    let proposal = drag.keyboard_release(17, reorder::Snapshot::Artwork(snap), &layout).unwrap();
    assert_eq!(proposal.source(), reorder::RowKey::Artwork(from));
    assert_eq!(proposal.destination(), placement);
    assert_eq!(proposal.route(), reorder::Route::Artwork(artwork::HostRoute::DragReorder));
    assert_eq!(
        snap.row_request(from, artwork::RowAction::Host(artwork::HostRoute::DragReorder)).err(),
        Some(artwork::Disabled::HostRequired(artwork::HostRoute::DragReorder))
    );
    assert!(source.calls.lock().unwrap().is_empty());
    assert_eq!(snap.rows().map(|r| r.key.layer()).collect::<Vec<_>>(), [8, 7, 6, 5, 4, 3, 2, 1]);
}

#[test]
fn model_material_aliases_actual_roles_and_property_ticket_deduplication() {
    let source = ModelRecorder::new();
    let mut owner = model::Inspector::new(&source).unwrap();
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let current = model_key(snap, 1);
    let mut list = view::model_view("model-dock", view::Geometry::new(300.0), snap);
    let props = property::material("model-dock", snap).unwrap();
    assert_eq!(
        props.target,
        property::Target::Material { key: current, scope: snap.scope(), revision: snap.revision() }
    );
    assert_eq!(property::suppress_inline_properties(&mut list, props.target), 5);
    let mut rows = Vec::new();
    collect_rows(&list.blocks, &mut rows);
    assert_eq!(rows.len(), 11); // 3 real meshes + 8 layer rows, not a stack per mesh
    let mut ids = HashSet::new();
    all_ids(&list.blocks, &mut ids);
    assert!(block(&list.blocks, &current.element_id()).badges.contains(&"Shared material"));
    let id = current.element_id();
    let view::Ticket::Material(stale) = action(&mut list, &id, "-visibility").take().unwrap() else {
        panic!("wrong route")
    };
    let view::Ticket::Material(ticket) = props.handle.choose_blend(13).unwrap() else { panic!("wrong route") };
    assert_eq!(owner.execute(ticket, artwork::Context::Ready), model::Outcome::Applied);
    assert_eq!(owner.execute(stale, artwork::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
    assert_eq!(source.calls.lock().unwrap().as_slice(), &[model::ModelCall::Layer(artwork::CoreCall::Blend(1, 13))]);
    assert_eq!(props.handle.step(1).err(), Some(property::Refusal::AlreadySubmitted));
    assert_eq!(source.supplied.lock().unwrap().layers.last().unwrap().blend, 19); // no simulated effect
}

#[test]
fn model_channel_and_part_change_without_revision_never_uses_matching_local_layer_id() {
    let source = ModelRecorder::new();
    let mut owner = model::Inspector::new(&source).unwrap();
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let color = model_key(snap, 1);
    let props = property::material("dock", snap).unwrap();
    let mut list = view::model_view("dock", view::Geometry::new(300.0), snap);
    let view::Ticket::Material(stale) = action(&mut list, &color.element_id(), "-visibility").take().unwrap() else {
        panic!("wrong route")
    };
    source.publish(|value| value.scope.channel = model::Channel::Roughness); // no revision increment
    let view::Ticket::Material(old) = props.handle.step(1).unwrap() else { panic!("wrong route") };
    assert_eq!(owner.execute(old, artwork::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
    assert_eq!(owner.execute(stale, artwork::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let rough = model_key(snap, 1);
    assert_eq!(rough.layer(), color.layer());
    assert_ne!(rough, color);
    let rename = property::MaterialRename::begin(snap, rough).unwrap();
    let view::Ticket::Material(old) = rename.commit("Wrong part").unwrap() else { panic!("wrong route") };
    source.publish(|value| {
        value.scope.part = 1;
        value.active_meshes = vec![2];
    });
    assert_eq!(owner.execute(old, artwork::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    assert_ne!(model_key(snap, 1), rough);
    assert!(!props.follow_material(snap));
    assert!(source.calls.lock().unwrap().is_empty());
}

#[test]
fn model_void_route_needs_verified_readback_other_channel_and_history_unavailable() {
    let source = ModelRecorder::new();
    let mut owner = model::Inspector::new(&source).unwrap();
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let current = model_key(snap, 1);
    let mut list = view::model_view("dock", view::Geometry::new(300.0), snap);
    let tray = format!("{}-roles", current.element_id());
    let rough = action(&mut list, &tray, "-tile-roughness");
    assert_eq!(
        rough.disabled,
        Some(view::Disabled::Material(model::Refusal::HostRequired(model::HostRoute::ChannelSwitch)))
    );
    assert!(rough.take().is_none());
    for act in [model::PanelAction::Undo, model::PanelAction::Redo] {
        assert_eq!(snap.panel_request(act).err(), Some(model::Refusal::HostRequired(model::HostRoute::History)));
    }
    let view::Ticket::Material(color) = action(&mut list, &tray, "-tile-color").take().unwrap() else {
        panic!("wrong route")
    };
    // The core's void method in this recorder did not change the actual
    // tile flag. Inspector refuses to invent a positive readback.
    assert_eq!(owner.execute(color, artwork::Context::Ready), model::Outcome::Uncertain);
    assert_eq!(source.calls.lock().unwrap().as_slice(), &[model::ModelCall::ChooseCurrentTile(model::Channel::Color)]);
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    assert!(!snap.tiles(current).unwrap()[0].selected);
}

#[test]
fn same_model_reader_different_inspector_and_borrowed_reorder_lease_refuse_retargeting() {
    let source = ModelRecorder::new();
    let mut first = model::Inspector::new(&source).unwrap();
    let mut next = model::Inspector::new(&source).unwrap();
    let snap = first.refresh(artwork::Context::Ready).unwrap();
    let original = model_key(snap, 2);
    let target = model_key(snap, 8);
    let tree = reorder::Tree::new(reorder::Snapshot::Material(snap)).unwrap();
    let layout = layout(&tree);
    let mut drag = reorder::CapturedDrag::begin_keyboard(tree, reorder::RowKey::Material(original), 1).unwrap();
    drag.keyboard_target(
        1,
        reorder::Snapshot::Material(snap),
        &layout,
        reorder::Position::Above(reorder::RowKey::Material(target)),
    )
    .unwrap();
    let props = property::material("dock", snap).unwrap();
    let view::Ticket::Material(foreign) = props.handle.step(1).unwrap() else { panic!("wrong route") };
    let other = next.refresh(artwork::Context::Ready).unwrap();
    assert_ne!(model_key(other, 2), original);
    assert_eq!(next.execute(foreign, artwork::Context::Ready), model::Outcome::Refused(model::Refusal::Stale));
    // Now other inspector observes a true external role/set transition,
    // while the original immutable model lease remains borrowed.
    source.publish(|s| {
        s.scope.part = 1;
        s.scope.channel = model::Channel::Metallic;
        s.active_meshes = vec![2];
    });
    let other = next.refresh(artwork::Context::Ready).unwrap();
    assert_eq!(
        drag.keyboard_release(1, reorder::Snapshot::Material(other), &layout).err(),
        Some(reorder::Refusal::Stale)
    );
    assert!(source.calls.lock().unwrap().is_empty());
}

#[test]
fn view_plan_and_sealed_tickets_are_worker_transportable_without_session_owner() {
    // A positive compile-time property (the separate EditHandle/Rc issue
    // is documented; do not make this assert on PropertyPlan or Inspector).
    fn send<T: Send>() {}
    send::<view::ViewPlan>();
    send::<view::Ticket>();
    send::<artwork::Request>();
    send::<model::Request>();
}

#[test]
fn core_refusal_consumes_view_epoch_and_property_bank_without_imagined_success() {
    let source = ArtworkRecorder::new();
    *source.refuse.lock().unwrap() = Some(artwork::Disabled::CoreMenu);
    let mut owner = artwork::Inspector::new(&source).unwrap();
    let snap = owner.refresh(artwork::Context::Ready).unwrap();
    let property = property::artwork("dock", snap).unwrap();
    let mut list = view::artwork_view("dock", view::Geometry::new(300.0), snap);
    let view::Ticket::Artwork(other) =
        action(&mut list, &flat_key(snap, 1).element_id(), "-visibility").take().unwrap()
    else {
        panic!("wrong route")
    };
    let view::Ticket::Artwork(ticket) = property.handle.choose_blend(13).unwrap() else { panic!("wrong route") };
    assert_eq!(owner.execute(ticket, artwork::Context::Ready), artwork::Outcome::Refused(artwork::Disabled::CoreMenu));
    assert_eq!(property.handle.step(1).err(), Some(property::Refusal::AlreadySubmitted));
    assert_eq!(owner.execute(other, artwork::Context::Ready), artwork::Outcome::Refused(artwork::Disabled::Stale));
    assert_eq!(source.calls.lock().unwrap().as_slice(), &[artwork::CoreCall::Blend(1, 13)]);
    assert_eq!(source.supplied.lock().unwrap().rows.last().unwrap().blend, 19);
}
