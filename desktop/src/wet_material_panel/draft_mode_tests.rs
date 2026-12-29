//! Native draft mode entry, not a material commit. Drive actual widgets
//! on an independent CanvasSession and verify its ordinary owners untouched.
use super::*;
use crate::oil_curing_panel::{FixtureAction, Sample};
use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

fn flow(s: WetSettings) -> (u16, u16, u16) {
    (s.drag, s.leveling, s.pressure_squeeze)
}
fn chosen() -> WetSettings {
    WetSettings {
        material: WetPigment::DeepBlue,
        bristle: WetBristle::Fan,
        continuous_contact: true,
        ribbon_strain: 300,
        bundle_cohesion: 673,
        bristle_drag_guidance: 831,
        relief_contact: 456,
        pigment_crowding: 333,
        film_depth_flow: 357,
        stroke_load: 190_000,
        binder_share: 512,
        drag: 615,
        leveling: 412,
        pressure_squeeze: 789,
        yield_threshold: 197,
        ..WetSettings::default()
    }
}
fn no_flow(s: WetSettings) -> WetSettings {
    WetSettings { drag: 0, leveling: 0, pressure_squeeze: 0, volatile_gradient_drag: 0, ..s }
}

#[test]
fn effective_mode_entry_is_one_transition_and_preserves_an_existing_active_recipe() {
    let mut panel = WetMaterialPanel::default();
    let active = chosen();
    let cure = CureSettings { depth: 2.0, ..CureSettings::default() };
    panel.initialize_draft(true, Some(active), Some(cure));
    assert!(panel.effective_age_draft());
    assert_eq!(panel.draft, active, "actual admitted active copy overrides scratch entry defaults");
    assert_eq!(panel.cure, cure);
    // Same retained age identity (the actual owner route in show):
    panel.select_draft_mode(true, true);
    assert_eq!(panel.draft, active);
    // A later initialization attempt must not recopy active or reset.
    panel.draft.leveling = 321;
    panel.initialize_draft(false, Some(WetSettings::default()), None);
    assert_eq!(panel.draft, WetSettings { leveling: 321, ..active });
    let deliberate = panel.draft;
    panel.select_draft_mode(false, true); // temporarily hidden chronological
    assert!(!panel.effective_age_draft());
    assert_eq!(panel.draft, deliberate);
    panel.select_draft_mode(true, true); // newly retained chronological owner
    assert!(panel.effective_age_draft());
    assert_eq!(panel.draft, no_flow(deliberate));
    panel.draft = active;
    panel.select_draft_mode(true, true); // next frame, no edge
    assert_eq!(panel.draft, active);
    panel.select_draft_mode(true, false); // retained palette-only
    assert!(!panel.effective_age_draft());
    assert_eq!(panel.draft, active);
    panel.select_draft_mode(true, true);
    assert_eq!(panel.draft, no_flow(active));
    assert_eq!(panel.cure, cure);

    // First visit to an age-retained layer with no active recipe adopts
    // contact-only entry defaults; a hidden age draft is never inferred.
    let mut clean = WetMaterialPanel::default();
    clean.initialize_draft(false, None, None);
    clean.select_draft_mode(true, true);
    assert_eq!(clean.draft, no_flow(WetSettings::default()));
}

#[test]
fn chronological_volatile_gradient_is_explicit_and_not_admitted_into_other_modes() {
    let mut panel = WetMaterialPanel::default();
    let selected = WetSettings { volatile_gradient_drag: -631, ..chosen() };
    assert_eq!(WetSettings::default().volatile_gradient_drag, 0);
    panel.initialize_draft(true, Some(selected), Some(CureSettings::default()));
    assert_eq!(panel.activation_draft(), selected);
    // Real catalogue mapping does not infer gradient polarity or chemistry.
    for id in 1..=100 {
        assert_eq!(selected.with_oil_study_aged_flow(id).unwrap().volatile_gradient_drag, -631);
        assert_eq!(selected.with_oil_study(id, true).unwrap().volatile_gradient_drag, 0);
    }
    panel.select_draft_mode(false, true);
    assert_eq!(panel.draft, selected);
    assert_eq!(panel.activation_draft(), WetSettings { volatile_gradient_drag: 0, ..selected });
    panel.select_draft_mode(true, true);
    assert_eq!(panel.draft, no_flow(selected));
    panel.draft.volatile_gradient_drag = 487;
    panel.select_draft_mode(true, true);
    assert_eq!(panel.activation_draft().volatile_gradient_drag, 487);
    panel.select_draft_mode(true, false);
    assert_eq!(panel.draft.volatile_gradient_drag, 487);
    assert_eq!(panel.activation_draft().volatile_gradient_drag, 0);

    // Actual panel widget is exposed only in effective chronological mode;
    // drawing it does not mutate the CanvasSession or activate a model.
    let session = CanvasSession::new(64, 64);
    let before = session.info();
    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let curing = CuringPanel::default();
    let frame = |panel: &mut WetMaterialPanel| {
        ctx.run_ui(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400., 2500.))), ..Default::default() },
            |ui| panel.show(ui, &session, &curing, None),
        )
    };
    let not_age = frame(&mut panel);
    assert!(visible(&not_age, tr("Volatile-gradient flow (virtual)")).is_none());
    panel.select_draft_mode(true, true);
    let age = frame(&mut panel);
    assert!(visible(&age, tr("Volatile-gradient flow (virtual)")).is_some());
    assert_eq!(panel.draft.volatile_gradient_drag, 0);
    let after = session.info();
    assert_eq!((after.revision, after.can_undo, after.can_redo), (before.revision, before.can_undo, before.can_redo));
    assert!(session.wet_material_settings().is_none());
}

fn visible(out: &egui::FullOutput, words: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.),
            egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, words)),
            _ => None,
        }
    }
    out.shapes.iter().find_map(|s| find(&s.shape, words).filter(|p| s.clip_rect.contains(*p)))
}
fn pointer(at: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
    ]
}

#[test]
fn native_continuous_contact_controls_clear_cohesion_without_touching_canvas() {
    let session = CanvasSession::new(64, 64);
    let before = session.info();
    let layers = session.layers();
    let edits = session.edits();
    let mut panel = WetMaterialPanel::default();
    let curing = CuringPanel::default();
    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400., 2500.));
    let mut now = 0.;
    let mut frame = |p: &mut WetMaterialPanel, events: Vec<Event>| {
        now += 1. / 60.;
        let mut out = ctx
            .run_ui(RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() }, |ui| {
                p.show(ui, &session, &curing, None)
            });
        out.textures_delta.clear();
        out
    };
    frame(&mut panel, vec![]);
    let draft = WetSettings { native_paper_contact: true, pressure_paper_reach: true, ..chosen() };
    panel.draft = draft;
    let out = frame(&mut panel, vec![]);
    assert!(visible(&out, tr("Paired bristle cohesion (virtual)")).is_some());
    assert!(visible(&out, tr("Bristle-guided drag (virtual)")).is_some());
    // The actual continuous-contact checkbox owns all dependent geometry.
    let at = visible(&out, tr("Continuous bristle contact")).unwrap();
    frame(&mut panel, pointer(at, true));
    frame(&mut panel, pointer(at, false));
    let out = frame(&mut panel, vec![]);
    let cached = WetSettings {
        continuous_contact: false,
        ribbon_strain: 0,
        bundle_cohesion: 0,
        bristle_drag_guidance: 0,
        pressure_squeeze: 0,
        relief_contact: 0,
        pressure_paper_reach: false,
        ..draft
    };
    assert_eq!(panel.draft, cached);
    let at = visible(&out, tr("Continuous bristle contact")).unwrap();
    frame(&mut panel, pointer(at, true));
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    assert_eq!(panel.draft, WetSettings { continuous_contact: true, ..cached });
    assert_eq!(session.wet_material_settings(), None);
    let after = session.info();
    assert_eq!((after.revision, after.can_undo, after.can_redo), (before.revision, before.can_undo, before.can_redo));
    assert_eq!(session.layers(), layers);
    assert_eq!(session.edits(), edits);
}

#[test]
fn native_start_empty_changes_only_finite_starting_charge_not_pickup_or_deposit() {
    let session = CanvasSession::new(64, 64);
    let before = session.info();
    let layers = session.layers();
    let edits = session.edits();
    let mut panel = WetMaterialPanel::default();
    let curing = CuringPanel::default();
    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400., 2500.));
    let mut now = 0.;
    let mut frame = |p: &mut WetMaterialPanel, events: Vec<Event>| {
        now += 1. / 60.;
        let mut out = ctx
            .run_ui(RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() }, |ui| {
                p.show(ui, &session, &curing, None)
            });
        out.textures_delta.clear();
        out
    };
    frame(&mut panel, vec![]);
    let draft = WetSettings { pickup: 425, deposit: 733, ..chosen() };
    panel.draft = draft;
    let out = frame(&mut panel, vec![]);
    let at = visible(&out, tr("Start empty")).unwrap();
    assert!(screen.contains(at));
    frame(&mut panel, pointer(at, true));
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    assert_eq!(panel.draft, WetSettings { stroke_load: 0, ..draft });
    // Another explicit charge preset still only replaces the same field.
    let out = frame(&mut panel, vec![]);
    let at = visible(&out, tr("Light")).unwrap();
    frame(&mut panel, pointer(at, true));
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    assert_eq!(panel.draft, WetSettings { stroke_load: 100_000, ..draft });
    assert_eq!(session.wet_material_settings(), None);
    let after = session.info();
    assert_eq!((after.revision, after.can_undo, after.can_redo), (before.revision, before.can_undo, before.can_redo));
    assert_eq!(session.layers(), layers);
    assert_eq!(session.edits(), edits);
}

#[test]
fn native_hidden_chronological_reentry_after_catalogue_and_independent_rgb_curing_controls() {
    let session = CanvasSession::new(64, 64);
    let before = session.info();
    let layers = session.layers();
    let edits = session.edits();
    let active_brush = session.current_brush();
    let mut panel = WetMaterialPanel::default();
    let mut curing = CuringPanel::default();
    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400., 2500.));
    let mut now = 0.;
    let mut frame = |p: &mut WetMaterialPanel, c: &CuringPanel, events: Vec<Event>| {
        now += 1. / 60.;
        let mut out = ctx
            .run_ui(RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() }, |ui| {
                p.show(ui, &session, c, None)
            });
        out.textures_delta.clear();
        out
    };
    let click =
        |p: &mut WetMaterialPanel,
         c: &CuringPanel,
         words: &str,
         frame: &mut dyn FnMut(&mut WetMaterialPanel, &CuringPanel, Vec<Event>) -> egui::FullOutput| {
            let out = frame(p, c, vec![]);
            let at = visible(&out, words).unwrap_or_else(|| panic!("actual native draft widget {words:?} not visible"));
            assert!(screen.contains(at));
            frame(p, c, pointer(at, true));
            frame(p, c, pointer(at, false));
            frame(p, c, vec![])
        };
    frame(&mut panel, &curing, vec![]);
    click(&mut panel, &curing, tr("Full spectral material"), &mut frame);
    assert!(panel.bound && !panel.chronological);
    assert_eq!(panel.draft, WetSettings::default());
    click(&mut panel, &curing, tr("Track chronological curing"), &mut frame);
    assert!(panel.effective_age_draft());
    assert_eq!(flow(panel.draft), (0, 0, 0));

    // Deliberately edited artist values; subsequent native frames must not
    // reinitialize them. A real catalogue button later changes its own fields.
    panel.draft = chosen();
    panel.cure = CureSettings { depth: 2.0, ..CureSettings::default() };
    let cure = panel.cure;
    let deliberate = panel.draft;
    frame(&mut panel, &curing, vec![]);
    assert_eq!(panel.draft, deliberate);
    click(&mut panel, &curing, tr("Full spectral material"), &mut frame);
    assert!(!panel.bound && panel.chronological && !panel.effective_age_draft());
    assert_eq!(panel.draft, deliberate);

    click(&mut panel, &curing, tr("Oil Studio material studies"), &mut frame);
    let expected = deliberate.with_oil_study(panel.study_id, false).unwrap();
    assert!(expected.leveling > 0 && expected.drag > 0 && expected.pressure_squeeze > 0);
    click(&mut panel, &curing, tr("Use material study as draft"), &mut frame);
    assert_eq!(panel.draft, expected, "legacy mapping uses the effective mode, not a disabled hidden flag");
    assert!(!panel.effective_age_draft());
    let study_id = panel.study_id;

    // Re-enabling Full spectral leaves the hidden checkbox already true;
    // the previous change-only logic leaked the three nonzero flow rates.
    click(&mut panel, &curing, tr("Full spectral material"), &mut frame);
    assert!(panel.bound && panel.chronological && panel.effective_age_draft());
    assert_eq!(panel.draft, no_flow(expected));
    assert_eq!(panel.study_id, study_id);
    assert_eq!(panel.cure, cure);
    panel.draft.drag = 133;
    panel.draft.leveling = 211;
    panel.draft.pressure_squeeze = 317;
    let accepted = panel.draft;
    for _ in 0..3 {
        frame(&mut panel, &curing, vec![]);
    }
    assert_eq!(panel.draft, accepted, "steady chronological redraw never overrides deliberate edits");

    // The separate A/B sample proposals are actual CuringPanel owners (the
    // model-only advance is explicit). No transport/brush/paint setting is
    // copied from either sample, and navigating back reads current source.
    curing.fixture_advance(24 * menrva_core::oil_curing::TICKS_PER_MODEL_HOUR);
    let model_ctx = Context::default();
    crate::look::install_fonts_now(&model_ctx);
    let mut model_time = 0.;
    let mut model_frame = |c: &mut CuringPanel, events: Vec<Event>| {
        model_time += 1. / 60.;
        let mut out = model_ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 1800.))),
                time: Some(model_time),
                events,
                ..Default::default()
            },
            |ui| c.show(ui),
        );
        out.textures_delta.clear();
    };
    for sample in [Sample::A, Sample::B] {
        model_frame(&mut curing, vec![]);
        let at = curing.fixture_action_rect(FixtureAction::Prepare(sample)).unwrap().center();
        model_frame(&mut curing, pointer(at, true));
        model_frame(&mut curing, pointer(at, false));
        let proposal = curing.prepared_proposal().expect("actual explicitly prepared sample");
        assert_eq!(proposal.sample, sample);
        let ticks = proposal.model_ticks();
        frame(&mut panel, &curing, vec![]);
        assert_eq!(panel.draft, accepted);
        assert_eq!(panel.cure, cure);
        assert_eq!(curing.prepared_proposal(), Some(proposal));
        assert_eq!(curing.prepared_proposal().unwrap().model_ticks(), ticks);
    }
    // Original RGB brush/color are independent native owners; their
    // explicitly requested ordinary changes cannot re-enter the age draft.
    assert_eq!(session.current_brush(), active_brush);
    let next = session
        .brush_library()
        .into_iter()
        .flat_map(|set| set.brushes)
        .find(|b| b.id != active_brush.id && b.id != 0)
        .expect("another actual stock brush");
    assert!(session.select_brush_by_id(next.id));
    session.set_color(0.21, 0.47, 0.68);
    let other_colour = session.color();
    let other_brush = session.current_brush();
    assert_eq!(other_brush.id, next.id);
    frame(&mut panel, &curing, vec![]);
    assert_eq!(panel.draft, accepted);
    assert_eq!(panel.cure, cure);
    assert_eq!(session.color(), other_colour);
    assert_eq!(session.current_brush(), other_brush);

    // The explicit aged catalogue control remains a legitimate deliberate
    // opt-in after entry; its real leveling value survives subsequent frames.
    let aged = accepted.with_oil_study_aged_flow(study_id).unwrap();
    click(&mut panel, &curing, tr("Use material study as draft"), &mut frame);
    assert_eq!(panel.draft, aged);
    frame(&mut panel, &curing, vec![]);
    assert_eq!(panel.draft, aged);
    click(&mut panel, &curing, tr("Track chronological curing"), &mut frame);
    assert!(!panel.effective_age_draft());
    assert_eq!(panel.draft, aged);
    click(&mut panel, &curing, tr("Track chronological curing"), &mut frame);
    assert_eq!(panel.draft, no_flow(aged));
    frame(&mut panel, &curing, vec![]);
    assert_eq!(panel.draft, no_flow(aged));

    assert_eq!(panel.draft.relief_contact, aged.relief_contact);
    assert_eq!(panel.draft.pigment_crowding, aged.pigment_crowding);
    assert_eq!(panel.draft.film_depth_flow, aged.film_depth_flow);
    let out = frame(&mut panel, &curing, vec![]);
    assert!(visible(&out, tr("Relief-skimming contact (virtual)")).is_some());
    assert!(visible(&out, tr("Pigment crowding (virtual)")).is_some());
    assert!(visible(&out, tr("Mobile-film depth response (virtual)")).is_some());
    click(&mut panel, &curing, tr("Continuous bristle contact"), &mut frame);
    assert!(!panel.draft.continuous_contact);
    assert_eq!(panel.draft.relief_contact, 0);
    click(&mut panel, &curing, tr("Continuous bristle contact"), &mut frame);
    assert!(panel.draft.continuous_contact);
    assert_eq!(panel.draft.relief_contact, 0, "disabled explicit contact is not silently restored");
    assert_eq!(panel.draft.pigment_crowding, aged.pigment_crowding, "composition response is independent of geometry");
    assert_eq!(panel.draft.film_depth_flow, aged.film_depth_flow);

    let after = session.info();
    assert_eq!((after.revision, after.can_undo, after.can_redo), (before.revision, before.can_undo, before.can_redo));
    assert_eq!(session.layers(), layers);
    assert_eq!(session.edits(), edits);
    assert!(session.wet_material_settings().is_none());
    assert!(session.wet_cure_settings().is_none());
    assert!(session.wet_cohort_receipt().is_none());
}

#[test]
#[ignore = "requires actual native GPU and original local CIE D65/1931 files"] // i18n: literal
fn native_retained_time_button_disables_for_hidden_owner_and_reenables_on_reveal() {
    use menrva_core::{HiddenBy, PenSample, PointerKind};
    let gpu = menrva_gpu::Gpu::headless().expect("actual native GPU"); // i18n: literal
    let session = CanvasSession::new(64, 64);
    session.use_gpu(gpu.clone());
    session.show_in(64, 64);
    let outside = session.layers().first().unwrap().id;
    let _ = session.add_layer();
    let child = session.add_layer();
    let group = session.combine_down(child).unwrap();
    assert!(session.select_layer(child));
    assert!(session.layers().iter().any(|l| l.current && l.id == child && l.parent == Some(group)));
    let original = |key| std::fs::read(std::env::var_os(key).expect("original local CIE fixture")).unwrap(); // i18n: literal
    let palette = Arc::new(
        Palette::authored_four(&original("PROCRAFT_PIGMENT_D65_CSV"), &original("PROCRAFT_PIGMENT_CMF_CSV")).unwrap(),
    );
    let settings = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: 512,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: 340,
        ..WetSettings::default()
    };
    session.set_brush_size(0.19);
    session.set_brush_opacity(0.84);
    assert!(session.set_bound_wet_material_settings(settings, Some(palette), Some(CureSettings::default())));
    let pen =
        |x, p, dt| PenSample { x, y: 32., pressure: p, tilt: 0.4, orientation: 0.6, roll: 0., time_ms: 100. + dt };
    session.stroke_begin(PointerKind::Stylus, vec![pen(18., 0.44, 0.)]);
    session.stroke_add(vec![pen(26., 0.8, 10.), pen(34., 0.55, 20.)]);
    session.stroke_end(vec![pen(43., 0.85, 30.)]);
    assert!(session.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    assert!(session.wet_cohort_receipt().is_some_and(|r| r.stroke.is_some()));
    let metadata = || {
        let i = session.bound_wet_material_info().unwrap();
        assert!(i.aged && i.cohorts > 0 && i.fragments > 0);
        (i.palette.id(), i.revision, i.clock, i.cohorts, i.fragments, i.max_advance_ticks)
    };
    let seeded = metadata();
    assert!(seeded.5 >= 8);
    let brush_receipt = session.wet_material_receipt();
    let age_receipt = session.wet_cohort_receipt();
    let _ = session.take_wet_material_notice();

    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1800., 3600.));
    let curing = CuringPanel::default();
    let mut panel = WetMaterialPanel::default();
    let mut now = 0.;
    let mut frame = |panel: &mut WetMaterialPanel, events: Vec<Event>| {
        now += 0.25;
        let mut out = ctx
            .run_ui(RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() }, |ui| {
                panel.show(ui, &session, &curing, None)
            });
        out.textures_delta.clear();
        out
    };
    let button = tr("Advance retained material time");
    let reasons = [
        tr("Show the parent group before advancing retained material time."),
        tr("Show the selected material layer before advancing retained material time."),
        tr("Exit solo visibility before advancing retained material time."),
    ];
    frame(&mut panel, vec![]);
    panel.ticks = 8;
    let visible_before = frame(&mut panel, vec![]);
    assert!(visible(&visible_before, button).is_some());
    assert!(reasons.iter().all(|r| visible(&visible_before, r).is_none()));

    // The child box is still on; its actual ancestor suppresses the
    // native owner while full retained metadata remains available.
    assert!(session.set_layer_visible(group, false));
    for (by, reason) in [HiddenBy::Group, HiddenBy::Itself, HiddenBy::Solo].into_iter().zip(reasons) {
        match by {
            HiddenBy::Group => {}
            HiddenBy::Itself => {
                assert!(session.set_layer_visible(group, true));
                assert!(session.set_layer_visible(child, false));
            }
            HiddenBy::Solo => {
                assert!(session.set_layer_visible(child, true));
                assert!(session.set_solo(Some(outside)));
            }
            _ => panic!("unexpected hidden-by witness"),
        }
        assert_eq!(session.hidden_by(), Some(by));
        let own = session.layers().into_iter().find(|l| l.id == child).unwrap();
        assert!(own.current);
        assert_eq!(own.visible, by != HiddenBy::Itself);
        assert_eq!(metadata(), seeded);
        let layer_state = session.layers();
        let info = session.info();
        let edits = session.edits();
        let _ = session.take_wet_material_notice();
        let out = frame(&mut panel, vec![]);
        assert!(visible(&out, reason).is_some());
        let at = visible(&out, button).expect("actual disabled control remains visible"); // i18n: literal
        assert!(screen.contains(at));
        frame(&mut panel, pointer(at, true));
        frame(&mut panel, pointer(at, false));
        frame(&mut panel, vec![]);
        // Before the fix, this click reached core, was refused, and
        // populated the panel's error notice despite the unchanged film.
        assert!(panel.notice.is_none());
        assert!(session.take_wet_material_notice().is_none());
        assert_eq!(metadata(), seeded);
        assert_eq!(session.wet_material_receipt(), brush_receipt);
        assert_eq!(session.wet_cohort_receipt(), age_receipt);
        assert_eq!(session.edits(), edits);
        assert_eq!(session.layers(), layer_state);
        let after = session.info();
        assert_eq!((after.revision, after.can_undo, after.can_redo), (info.revision, info.can_undo, info.can_redo));
        assert_eq!(panel.ticks, 8);
    }

    // A positive control uses that same native action after actual
    // effective visibility restoration, not a direct test-only advance.
    assert!(session.set_solo(None));
    assert_eq!(session.hidden_by(), None);
    assert_eq!(metadata(), seeded);

    // Even on the revealed owner with valid time budget, an actual
    // unlifted pen must prevent the native control dispatch. The same
    // panel's climate draft is still visible and editable.
    session.stroke_begin(PointerKind::Stylus, vec![pen(19., 0.6, 1000.)]);
    session.stroke_add(vec![pen(29., 0.9, 1010.)]);
    let reason = session.wet_material_edit_input_refusal().unwrap();
    let edits = session.edits();
    let versions = session.layer_versions();
    let out = frame(&mut panel, vec![]);
    assert!(visible(&out, reason).is_some());
    assert!(visible(&out, tr("Hypothetical temperature °C")).is_some());
    let at = visible(&out, button).unwrap();
    frame(&mut panel, pointer(at, true));
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    assert!(panel.notice.is_none());
    assert!(session.take_wet_material_notice().is_none());
    assert_eq!(session.wet_material_edit_input_refusal(), Some(reason));
    assert_eq!(metadata(), seeded);
    assert_eq!(session.edits(), edits);
    assert_eq!(session.layer_versions(), versions);
    assert_eq!(session.wet_material_receipt(), brush_receipt);
    assert_eq!(session.wet_cohort_receipt(), age_receipt);
    // Independent actual core authority remains even for a stale caller.
    assert!(!session.advance_bound_wet_material(chemistry::Environment::default(), 8));
    assert_eq!(session.take_wet_material_notice(), Some((reason.to_owned(), true)));
    assert_eq!(session.edits(), edits);
    assert_eq!(metadata(), seeded);
    session.stroke_cancel();
    let _ = session.take_wet_material_notice();
    assert!(session.wet_material_edit_input_refusal().is_none());
    assert_eq!(metadata(), seeded);
    let edits = session.edits();
    let out = frame(&mut panel, vec![]);
    assert!(visible(&out, reason).is_none());
    assert!(reasons.iter().all(|r| visible(&out, r).is_none()));
    let at = visible(&out, button).unwrap();
    frame(&mut panel, pointer(at, true));
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    let after = metadata();
    assert_eq!(after.0, seeded.0);
    assert_eq!(after.1, seeded.1 + 1);
    assert_eq!(after.2, seeded.2 + 8);
    // Public edits counts both document revision and native history step.
    assert_eq!(session.edits(), edits + 2);
    assert!(panel.notice.as_ref().is_some_and(|(_, error)| !error));
    assert!(session.wet_cohort_receipt().and_then(|r| r.advance).is_some_and(|a| a.ticks == 8));
    assert_eq!(gpu.errors(), 0);
}

#[test]
fn native_absolute_setting_button_waits_for_real_pen_and_applies_after_actual_lift() {
    use menrva_core::{PenSample, PointerKind};

    let gpu = menrva_gpu::Gpu::headless().expect("actual native GPU"); // i18n: literal
    let session = CanvasSession::new(64, 64);
    session.use_gpu(gpu.clone());
    session.show_in(64, 64);
    let owner = session.layers().first().unwrap().id;
    let settings = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: 512,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: 340,
        ..WetSettings::default()
    };
    session.set_brush_size(0.19);
    session.set_brush_opacity(0.84);
    assert!(session.set_wet_material_settings(Some(settings)));
    let p = |x, y, pressure, time_ms| PenSample { x, y, pressure, tilt: 0.4, orientation: 0.6, roll: 0., time_ms };
    session.stroke_begin(PointerKind::Stylus, vec![p(18., 24., 0.44, 100.)]);
    session.stroke_add(vec![p(27., 24., 0.85, 110.), p(36., 24., 0.55, 120.)]);
    session.stroke_end(vec![p(45., 24., 0.82, 130.)]);
    let seeded = session.wet_material_receipt();
    assert!(seeded.is_some_and(|r| r.deposited > 0));
    let _ = session.take_wet_material_notice();

    // A genuinely evolved independent sample, prepared through the actual
    // native CuringPanel action. It is a bounded virtual fraction, not
    // a synthetic proposal or measured property of the painting.
    let mut curing = CuringPanel::default();
    curing.fixture_advance(3 * 24 * chemistry::TICKS_PER_MODEL_HOUR);
    let model_ctx = Context::default();
    crate::look::install_fonts_now(&model_ctx);
    let mut now = 0.;
    let mut show_model = |c: &mut CuringPanel, events: Vec<Event>| {
        now += 0.1;
        let mut out = model_ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 1800.))),
                time: Some(now),
                events,
                ..Default::default()
            },
            |ui| {
                c.show(ui);
            },
        );
        out.textures_delta.clear();
    };
    show_model(&mut curing, vec![]);
    let at = curing.fixture_action_rect(FixtureAction::Prepare(Sample::A)).unwrap().center();
    show_model(&mut curing, pointer(at, true));
    show_model(&mut curing, pointer(at, false));
    let proposal = curing.prepared_proposal().unwrap();
    let target = proposal.target_fixed_q16();
    assert!(target > 0);

    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let mut panel = WetMaterialPanel::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1800., 3600.));
    let mut now = 0.;
    let mut frame = |panel: &mut WetMaterialPanel, events: Vec<Event>| {
        now += 0.1;
        let mut out = ctx
            .run_ui(RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() }, |ui| {
                panel.show(ui, &session, &curing, None)
            });
        out.textures_delta.clear();
        out
    };
    let button = tr("Apply model setting target to current material layer");
    let out = frame(&mut panel, vec![]);
    assert!(visible(&out, button).is_some());
    assert!(session.wet_material_edit_input_refusal().is_none());

    session.stroke_begin(PointerKind::Stylus, vec![p(18., 43., 0.44, 500.)]);
    session.stroke_add(vec![p(28., 43., 0.85, 510.)]);
    let edits = session.edits();
    let versions = session.layer_versions();
    let reason = session.wet_material_edit_input_refusal().unwrap();
    let out = frame(&mut panel, vec![]);
    assert!(visible(&out, reason).is_some());
    let at = visible(&out, button).unwrap();
    assert!(screen.contains(at));
    frame(&mut panel, pointer(at, true));
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    assert!(panel.notice.is_none());
    assert!(session.take_wet_material_notice().is_none());
    assert_eq!(session.wet_material_edit_input_refusal(), Some(reason));
    assert_eq!(session.edits(), edits);
    assert_eq!(session.layer_versions(), versions);
    assert_eq!(session.wet_material_receipt(), seeded);
    assert_eq!(curing.prepared_proposal(), Some(proposal));
    assert!(!session.apply_wet_setting_target(target));
    assert_eq!(session.take_wet_material_notice(), Some((reason.to_owned(), true)));
    assert_eq!(session.edits(), edits);

    session.stroke_add(vec![p(36., 43., 0.55, 520.)]);
    session.stroke_end(vec![p(45., 43., 0.82, 530.)]);
    assert!(session.wet_material_edit_input_refusal().is_none());
    assert!(session.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    assert_ne!(session.layer_versions(), versions);
    let visible_before = session.layer_thumbnail(owner, 64).unwrap();
    let before = session.edits();
    let out = frame(&mut panel, vec![]);
    assert!(visible(&out, reason).is_none());
    let at = visible(&out, button).unwrap();
    frame(&mut panel, pointer(at, true));
    assert_eq!(session.edits(), before);
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    assert_eq!(session.edits(), before + 2);
    let receipt = session.wet_material_receipt().unwrap();
    assert!(receipt.fixed > 0);
    assert!(panel.notice.as_ref().is_some_and(|(_, error)| !error));
    assert_eq!(curing.prepared_proposal(), Some(proposal));
    let edited = session.layer_thumbnail(owner, 64).unwrap();
    assert!(session.undo().is_some());
    assert_eq!(session.layer_thumbnail(owner, 64).unwrap(), visible_before);
    assert!(session.redo().is_some());
    assert_eq!(session.layer_thumbnail(owner, 64).unwrap(), edited);
    assert_eq!(gpu.errors(), 0);
}

#[test]
#[ignore = "requires real native GPU and original local CIE D65/1931 sources"] // i18n: literal
fn native_retained_climate_controls_are_future_drafts_not_partial_pen_or_fresh_setup_authority() {
    use menrva_core::{PenSample, PointerKind};
    let gpu = menrva_gpu::Gpu::headless().expect("actual native GPU"); // i18n: literal
    let session = CanvasSession::new(64, 64);
    session.use_gpu(gpu.clone());
    session.show_in(64, 64);
    let original = |key| std::fs::read(std::env::var_os(key).expect("original local CIE fixture")).unwrap(); // i18n: literal
    let palette = Arc::new(
        Palette::authored_four(&original("PROCRAFT_PIGMENT_D65_CSV"), &original("PROCRAFT_PIGMENT_CMF_CSV")).unwrap(),
    );
    let loaded = CureSettings {
        formulation: chemistry::Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
        depth: 0.5,
        initial_oxygen: 1.,
        conditioning: 0.4,
    };
    let pending = CureSettings {
        formulation: chemistry::Formulation { oil: OilFamily::WalnutLike, medium: Medium::Bodied },
        depth: 2.,
        initial_oxygen: 0.2,
        conditioning: 0.85,
    };
    let base = WetSettings {
        material: WetPigment::WarmEarth,
        continuous_contact: true,
        stroke_load: 180_000,
        binder_share: 512,
        mobility: 0,
        drag: 0,
        leveling: 0,
        viscosity: 0,
        pickup: 0,
        deposit: 750,
        ..WetSettings::default()
    };
    session.set_brush_size(0.26);
    session.set_brush_opacity(0.88);
    session.set_input_settings(0., 0., 0., 0., true, vec![]);
    session.set_pen_pressure_scale(1.);
    session.set_pen_tilt_known(true);
    assert!(session.set_bound_wet_material_settings(base, Some(palette.clone()), Some(loaded)));
    let paint = |x0: f32, x1: f32, y: f32, n: u32, time: f64| {
        let sample = |i: u32| PenSample {
            x: x0 + (x1 - x0) * i as f32 / (n - 1) as f32,
            y,
            pressure: 0.82,
            tilt: 0.31,
            orientation: 0.6,
            roll: 0.,
            time_ms: time + f64::from(i) * 9.,
        };
        session.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
        session.stroke_add((1..n - 1).map(sample).collect());
        session.stroke_end(vec![sample(n - 1)]);
    };
    paint(13., 51., 32., 35, 100.);
    assert!(session.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    let first_climate = chemistry::Environment::new_independent(20., 0.25, 0.8, 1., 1., 0.75).unwrap();
    assert!(session.advance_bound_wet_material(first_climate, 8 * 72));
    assert!(session.wet_material_receipt().unwrap().fixed > 0);
    let pickup = WetSettings { stroke_load: 0, deposit: 0, pickup: 420, mobility: 1024, ..base };
    assert!(session.set_bound_wet_material_settings(pickup, None, Some(loaded)));
    session.set_brush_size(0.19);
    let owner = session.layers().iter().find(|l| l.current).unwrap().id;
    let info = || {
        let i = session.bound_wet_material_info().unwrap();
        (i.palette.id(), i.revision, i.clock, i.cohorts, i.fragments, i.max_advance_ticks)
    };
    let retained = info();
    assert_eq!((retained.2, retained.3), (8 * 72, 1));
    let marker = session.capture_wet_optical_cell([32, 32]).unwrap();
    assert!(session.wet_optical_capture_current(&marker));
    let old_r = session.wet_material_receipt();
    let old_age = session.wet_cohort_receipt();
    let edits = session.edits();
    let _ = session.take_wet_material_notice();

    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1800., 3600.));
    let curing = CuringPanel::default();
    let mut panel = WetMaterialPanel::default();
    let mut time = 0.;
    let mut frame = |panel: &mut WetMaterialPanel, events: Vec<Event>| {
        time += 0.1;
        let mut out = ctx
            .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                panel.show(ui, &session, &curing, None)
            });
        out.textures_delta.clear();
        out
    };
    frame(&mut panel, vec![]);
    assert_eq!(panel.cure, loaded);
    assert_eq!(panel.draft, pickup);
    let default_climate = panel.boundary.environment(panel.temperature, panel.humidity, panel.oxygen).unwrap();
    let labels = [tr("Hypothetical temperature °C"), tr("Relative humidity"), tr("Boundary oxygen activity")];
    let widths = ctx.global_style().spacing.slider_width;
    // Test-only response rectangles come from the real native Sliders,
    // not invented label offsets. Drive their actual track with input.
    let fractions = [0.79, 0.84, 0.26];
    for (i, fraction) in fractions.into_iter().enumerate() {
        let out = frame(&mut panel, vec![]);
        assert!(visible(&out, labels[i]).is_some());
        let r = panel.climate_rects[i].expect("actual native climate control"); // i18n: literal
        let at = egui::pos2(r.left() + fraction * widths.min(r.width()), r.center().y);
        assert!(screen.contains(at) && r.contains(at));
        frame(&mut panel, pointer(at, true));
        frame(&mut panel, pointer(at, false));
        frame(&mut panel, vec![]);
    }
    assert!(panel.temperature > default_climate.temperature_c());
    assert!(panel.humidity > default_climate.relative_humidity());
    assert!(panel.oxygen < default_climate.oxygen_activity());
    let env = panel.boundary.environment(panel.temperature, panel.humidity, panel.oxygen).unwrap();
    assert_ne!(env, default_climate);
    let out = frame(&mut panel, vec![]);
    let independent = visible(&out, tr("Independent boundary exchange")).unwrap();
    frame(&mut panel, pointer(independent, true));
    frame(&mut panel, pointer(independent, false));
    let out = frame(&mut panel, vec![]);
    assert!(visible(&out, tr("Volatile loss factor (0–1)")).is_some());
    assert!(visible(&out, tr("Humidity conditioning factor (0–1)")).is_some());
    let chosen = panel.boundary.environment(panel.temperature, panel.humidity, panel.oxygen).unwrap();
    assert_eq!(chosen, env); // initial independent factors equal linked ones
    let _ = frame(&mut panel, vec![]);
    assert!(panel.notice.is_none());
    assert_eq!(info(), retained);
    assert!(session.wet_optical_capture_current(&marker));
    assert_eq!(session.edits(), edits);
    assert_eq!(session.wet_material_receipt(), old_r);
    assert_eq!(session.wet_cohort_receipt(), old_age);
    assert_eq!(session.wet_cure_settings(), Some(loaded));

    // A future starting-supply draft is separate, too. This is an
    // explicit test fixture draft assignment, not a native application
    // or a claim about which source the stored material uses.
    panel.cure = pending;
    frame(&mut panel, vec![]);
    assert_eq!(panel.cure, pending);
    assert_eq!(session.wet_cure_settings(), Some(loaded));
    assert!(session.wet_optical_capture_current(&marker));
    assert_eq!(session.edits(), edits);
    paint(27.5, 37.5, 32., 12, 2000.);
    let r = session.wet_material_receipt().unwrap();
    assert!(r.picked > 0 && r.picked < u64::from(base.stroke_load) && r.introduced == 0 && r.deposited == 0);
    assert_eq!(r.picked, u64::from(r.returned));
    let after_pickup = info();
    assert_eq!(after_pickup.0, retained.0);
    assert_eq!(after_pickup.1, retained.1 + 1);
    assert_eq!((after_pickup.2, after_pickup.3), (retained.2, retained.3));
    assert_eq!(session.wet_cohort_receipt().unwrap().clock, retained.2);
    assert_eq!(session.wet_cure_settings(), Some(loaded));
    frame(&mut panel, vec![]);
    assert_eq!(panel.cure, pending);
    assert_eq!(panel.boundary.environment(panel.temperature, panel.humidity, panel.oxygen).unwrap(), chosen);

    // Native explicit action consumes only the actual climate draft. On
    // the same real checked source after undo, direct native advancement
    // with those precise widget values is an independent UI-route oracle.
    panel.ticks = 8;
    let out = frame(&mut panel, vec![]);
    let at = visible(&out, tr("Advance retained material time")).unwrap();
    let before = session.edits();
    frame(&mut panel, pointer(at, true));
    assert_eq!(session.edits(), before);
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    assert_eq!(session.edits(), before + 2);
    let timed = info();
    assert_eq!(timed.1, after_pickup.1 + 1);
    assert_eq!(timed.2, after_pickup.2 + 8);
    let timed_r = session.wet_material_receipt();
    let timed_age = session.wet_cohort_receipt();
    let timed_cell = session.capture_wet_optical_cell([32, 32]).unwrap();
    let timed_image = session.layer_thumbnail(owner, 64).unwrap();
    assert!(timed_age.as_ref().is_some_and(|r| r.advance.as_ref().is_some_and(|a| a.ticks == 8)));
    assert_eq!(session.wet_cure_settings(), Some(loaded));
    assert_eq!(panel.cure, pending);
    assert!(session.undo().is_some());
    assert_eq!(info(), after_pickup);
    assert!(session.advance_bound_wet_material(chosen, 8));
    assert_eq!(info(), timed);
    assert_eq!(session.wet_material_receipt(), timed_r);
    assert_eq!(session.wet_cohort_receipt(), timed_age);
    let reproduced = session.capture_wet_optical_cell([32, 32]).unwrap();
    assert_eq!(reproduced.cell(), timed_cell.cell());
    assert_eq!(reproduced.age_clock(), timed_cell.age_clock());
    assert_eq!(reproduced.revision(), timed_cell.revision());
    assert_eq!(session.layer_thumbnail(owner, 64).unwrap(), timed_image);
    assert_eq!(session.wet_cure_settings(), Some(loaded));
    assert_eq!(panel.cure, pending);
    assert_eq!(gpu.errors(), 0);
}

#[test]
#[ignore = "requires real native GPU and original local CIE D65/1931 source files"] // i18n: literal
fn native_retained_time_press_cannot_follow_current_selection_to_ordinary_or_hidden_layer() {
    use menrva_core::{HiddenBy, PenSample, PointerKind};
    let gpu = menrva_gpu::Gpu::headless().expect("actual native GPU"); // i18n: literal
    let session = CanvasSession::new(64, 64);
    session.use_gpu(gpu.clone());
    session.show_in(64, 64);
    let other = session.layers().first().unwrap().id;
    session.set_color(0.12, 0.28, 0.81);
    assert!(session.fill_layer(other));
    let owner = session.add_layer();
    assert!(session.select_layer(owner));
    assert_ne!(other, owner);
    let original = |key| std::fs::read(std::env::var_os(key).expect("original local CIE fixture")).unwrap(); // i18n: literal
    let palette = Arc::new(
        Palette::authored_four(&original("PROCRAFT_PIGMENT_D65_CSV"), &original("PROCRAFT_PIGMENT_CMF_CSV")).unwrap(),
    );
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: 512,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: 340,
        ..WetSettings::default()
    };
    session.set_brush_size(0.19);
    session.set_brush_opacity(0.84);
    assert!(session.set_bound_wet_material_settings(recipe, Some(palette.clone()), Some(CureSettings::default())));
    let pen =
        |x, p, dt| PenSample { x, y: 32., pressure: p, tilt: 0.4, orientation: 0.6, roll: 0., time_ms: 100. + dt };
    session.stroke_begin(PointerKind::Stylus, vec![pen(18., 0.44, 0.)]);
    session.stroke_add(vec![pen(26., 0.8, 10.), pen(34., 0.55, 20.)]);
    session.stroke_end(vec![pen(43., 0.85, 30.)]);
    assert!(session.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    let metadata = || {
        let i = session.bound_wet_material_info().unwrap();
        assert!(i.aged && i.cohorts > 0 && i.fragments > 0);
        (i.palette.id(), i.revision, i.clock, i.cohorts, i.fragments, i.max_advance_ticks)
    };
    let seeded = metadata();
    assert_eq!(seeded.0, palette.id());
    assert_eq!(seeded.2, 0);
    assert!(seeded.5 >= 8);
    let old_receipt = session.wet_material_receipt();
    let old_age = session.wet_cohort_receipt();
    let _ = session.take_wet_material_notice();
    let layer_version = |id| session.layer_versions().into_iter().find(|v| v.id == id).unwrap().version;
    // Public optical capture identity includes canvas, selected layer,
    // visible version, exact material binding receipt and ALL seven
    // private plane IDs/versions. Its current predicate is a strong
    // source-identity witness; the readback itself samples a real cell.
    let original_source = [[32, 32], [31, 31], [33, 32], [34, 31], [30, 33], [28, 32], [36, 32]]
        .into_iter()
        .find_map(|at| {
            let c = session.capture_wet_optical_cell(at).unwrap();
            (c.cell().height() > 0).then_some(c)
        })
        .expect("actual painted positive material witness"); // i18n: literal
    assert_eq!(original_source.layer(), owner);
    assert_eq!(original_source.age_clock(), Some(0));
    assert!(original_source.cell().height() > 0);
    assert!(session.wet_optical_capture_current(&original_source));
    let original_owner_image = session.layer_thumbnail(owner, 64).unwrap();
    let original_other_image = session.layer_thumbnail(other, 64).unwrap();
    assert!(original_owner_image.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    assert!(original_other_image.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    let painted_versions = [layer_version(owner), layer_version(other)];

    let ctx = Context::default();
    crate::look::install_fonts_now(&ctx);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1800., 3600.));
    let curing = CuringPanel::default();
    let mut panel = WetMaterialPanel::default();
    let mut time = 0.;
    let mut frame = |panel: &mut WetMaterialPanel, events: Vec<Event>| {
        time += 0.1;
        let mut out = ctx
            .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                panel.show(ui, &session, &curing, None)
            });
        out.textures_delta.clear();
        out
    };
    let advance = tr("Advance retained material time");
    frame(&mut panel, vec![]);
    panel.ticks = 8;
    let panel_draft = (panel.draft, panel.cure, panel.bound, panel.chronological, panel.ticks);

    for hidden in [false, true] {
        if hidden {
            assert!(session.set_layer_visible(other, false));
        }
        assert!(session.layers().iter().any(|l| l.id == owner && l.current && l.visible));
        assert_eq!(session.hidden_by(), None);
        assert_eq!(metadata(), seeded);
        let before = session.edits();
        let _ = session.take_wet_material_notice();
        let out = frame(&mut panel, vec![]);
        let at = visible(&out, advance).expect("actual current native age action"); // i18n: literal
        assert!(screen.contains(at));
        frame(&mut panel, pointer(at, true)); // actual press; not a release
        assert_eq!(session.edits(), before);
        assert!(panel.notice.is_none());
        assert_eq!(metadata(), seeded);
        assert_eq!(session.wet_cohort_receipt(), old_age);

        // Native current owner changes before the old button's release.
        // The first case shows B in a held-pointer frame; the second
        // releases on the very first B frame (no frame delay to depend on).
        assert!(session.select_layer(other));
        assert!(session.layers().iter().any(|l| l.id == other && l.current && l.visible != hidden));
        assert_eq!(session.hidden_by(), hidden.then_some(HiddenBy::Itself));
        assert!(session.bound_wet_material_info().is_none());
        assert!(!session.wet_optical_capture_current(&original_source));
        let selected = session.layers();
        let before = session.edits();
        let state = session.info();
        // Selection is a legitimate document step; compare from its
        // finished state, so that it cannot be confused with age advance.
        let _ = session.take_wet_material_notice();
        if !hidden {
            assert!(visible(&frame(&mut panel, vec![]), advance).is_none());
        }
        assert!(visible(&frame(&mut panel, pointer(at, false)), advance).is_none());
        assert!(visible(&frame(&mut panel, vec![]), advance).is_none());
        // The old pointer release did not dispatch an advance, nor did
        // it substitute any other visible control or mutate ordinary B.
        assert!(panel.notice.is_none());
        assert_eq!((panel.draft, panel.cure, panel.bound, panel.chronological, panel.ticks), panel_draft);
        assert!(session.take_wet_material_notice().is_none());
        assert_eq!(session.layers(), selected);
        assert_eq!(session.edits(), before);
        assert_eq!(session.wet_material_receipt(), old_receipt);
        assert_eq!(session.wet_cohort_receipt(), old_age);
        let after = session.info();
        assert_eq!((after.revision, after.can_undo, after.can_redo), (state.revision, state.can_undo, state.can_redo));

        // Independent authority: even a caller retaining a stale A
        // instruction cannot submit it against currently selected B.
        assert!(!session.advance_bound_wet_material(chemistry::Environment::default(), 8));
        let (why, error) = session.take_wet_material_notice().unwrap();
        assert!(error);
        if hidden {
            assert!(why.contains("visible ordinary paint layer"));
        } else {
            assert!(why.contains("Another oil store is present"));
        }
        assert_eq!(session.edits(), before);
        assert_eq!(session.layers(), selected);
        assert_eq!(session.wet_material_receipt(), old_receipt);
        assert_eq!(session.wet_cohort_receipt(), old_age);
        assert_eq!([layer_version(owner), layer_version(other)], painted_versions);

        // Re-select A after the pointer has actually lifted. A fresh
        // frame cannot consume the old click. No clock, material binding
        // or source plane version ever changed on the old owner.
        assert!(session.select_layer(owner));
        assert_eq!(session.hidden_by(), None);
        let review = session.edits();
        let out = frame(&mut panel, vec![]);
        assert!(visible(&out, advance).is_some());
        assert_eq!(session.edits(), review);
        assert_eq!(metadata(), seeded);
        assert!(session.wet_optical_capture_current(&original_source));
        let current = session.capture_wet_optical_cell(original_source.at()).unwrap();
        assert_eq!(current.layer(), owner);
        assert_eq!(current.cell(), original_source.cell());
        assert_eq!(current.age_clock(), original_source.age_clock());
        assert_eq!(current.revision(), original_source.revision());
        assert_eq!(current.palette().id(), original_source.palette().id());
        assert_eq!(session.layer_thumbnail(owner, 64).unwrap(), original_owner_image);
        assert_eq!(session.layer_thumbnail(other, 64).unwrap(), original_other_image);
    }

    // New, deliberate A press and release must still be effective;
    // prove the old stale gesture did not globally disable the widget.
    let action = session.edits();
    let out = frame(&mut panel, vec![]);
    let at = visible(&out, advance).unwrap();
    frame(&mut panel, pointer(at, true));
    assert_eq!(session.edits(), action);
    assert_eq!(metadata(), seeded);
    frame(&mut panel, pointer(at, false));
    frame(&mut panel, vec![]);
    let advanced = metadata();
    assert_eq!(advanced.0, seeded.0);
    assert_eq!(advanced.1, seeded.1 + 1);
    assert_eq!(advanced.2, seeded.2 + 8);
    assert_eq!(session.edits(), action + 2);
    assert!(panel.notice.as_ref().is_some_and(|(_, error)| !error));
    assert!(session.wet_cohort_receipt().and_then(|r| r.advance).is_some_and(|a| a.ticks == 8));
    assert!(!session.wet_optical_capture_current(&original_source));
    assert_eq!(layer_version(other), painted_versions[1]);
    assert_eq!(session.layer_thumbnail(other, 64).unwrap(), original_other_image);
    assert_eq!(gpu.errors(), 0);
}
