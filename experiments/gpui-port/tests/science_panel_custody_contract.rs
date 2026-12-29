//! Actual, unshown core sessions through the public GPUI science and colour
//! panel owners. No replacement session, synthetic native material owner,
//! simulated device-loss, native renderer, or physical calibration.
#![cfg(feature = "core-adapter")]

use std::sync::Arc;

use menrva_core::{
    CanvasSession, LayerType, ScientificSource, ThumbnailImage, material_status::MaterialOwnerKind, munsell,
    picture_png,
};
use menrva_gpui_experiment::{
    brush_panel::{BrushError, BrushIntent, BrushPanel, OILS},
    canvas_adapter::CanvasInputOwner,
    colour_panel::{ColourError, ColourIntent, ColourPanel, Selection},
    dispatch::SessionToken,
    science_studio::{Areas, Ground, Host, Inputs, Port, Publication, Reading, Study},
};

fn paint_layer(s: &CanvasSession) -> Result<u64, String> {
    s.layers()
        .into_iter()
        .find(|l| l.current && l.kind == LayerType::Paint)
        .map(|l| l.id)
        .ok_or("No paint layer".into())
}

fn owner(s: &Arc<CanvasSession>) -> Result<(CanvasInputOwner, SessionToken), String> {
    CanvasInputOwner::new(Arc::clone(s), 8, 16).map_err(|e| format!("{e:?}"))
}

fn input<'a>(s: &'a Arc<CanvasSession>, token: SessionToken, colour: Option<&'a ColourPanel>) -> Inputs<'a> {
    Inputs { session: s, token, colour, reference_index: 0, chosen_pixel: None }
}

// These are actual observable authoring and custody records, not a fake
// CanvasSession. Retain the exact imported reference bytes too.
fn authored(s: &CanvasSession) -> impl PartialEq + std::fmt::Debug {
    (
        s.color(),
        s.profile(),
        s.layers(),
        s.current_brush(),
        s.edits(),
        s.edits_saved(),
        s.reference_picture(),
        s.material_custody_status(),
        s.wet_material_settings(),
        s.live_oil_preset(),
        s.info().revision,
    )
}

fn stage(s: &CanvasSession, notation: &str) -> Result<ColourPanel, String> {
    let mut panel = ColourPanel::read(s, None).map_err(|e| e.to_string())?;
    panel.apply(s, ColourIntent::Notation(notation.to_owned())).map_err(|e| e.to_string())?;
    Ok(panel)
}

fn atlas_index(publication: &Publication) -> Option<usize> {
    publication.available().atlas.as_ref().map(|a| a.index)
}

fn assert_atlas(publication: &Publication, notation: &str) -> Result<(), String> {
    let exact = munsell::lookup_notation(notation).ok_or("Missing actual atlas row")?;
    let a = publication.available().atlas.as_ref().ok_or("No admitted atlas")?;
    assert_eq!((a.index, a.notation.as_str()), (exact, notation));
    assert_eq!(Some(a.source), munsell::source_metrics(exact));
    Ok(())
}

fn set_reference(s: &CanvasSession, left: [u8; 4], right: [u8; 4]) -> Result<(), String> {
    let rgba = [left, right].concat();
    let png = picture_png(&ThumbnailImage { width: 2, height: 1, rgba }, &[]).ok_or("Actual reference PNG encode")?;
    s.set_reference_picture(png);
    Ok(())
}

fn poll(host: &mut Host, input: Inputs<'_>, settled: bool) -> Result<Publication, String> {
    host.poll(input, settled).map_err(|e| format!("{e:?}"))?.ok_or("Missing study publication".into())
}

fn reference_study() -> Study {
    Study::Regions { source: ScientificSource::Reference(0), areas: Areas::LeftRight, ground: Ground::Coverage }
}

#[test]
fn foreign_staged_atlas_cannot_be_published_as_active_document_source() -> Result<(), String> {
    let a = CanvasSession::new(8, 8);
    let b = CanvasSession::new(8, 8);
    assert!(a.native_atlas_target() != b.native_atlas_target());
    for session in [&a, &b] {
        assert!(session.set_new_profile("sRGB IEC61966-2.1".to_owned()));
        session.set_color(0.25, 0.5, 0.75);
        assert!(!session.canvas_made());
    }
    let a_before = authored(&a);
    let b_before = authored(&b);
    let panel_a = stage(&a, "N 0/")?;
    let panel_b = stage(&b, "N 5/")?;
    let (_a_owner, a_token) = owner(&a)?;
    let (_b_owner, b_token) = owner(&b)?;

    let (_, same_a) = Host::open(input(&a, a_token, Some(&panel_a)));
    let (_, same_b) = Host::open(input(&b, b_token, Some(&panel_b)));
    assert_atlas(same_a.published(), "N 0/")?;
    assert_atlas(same_b.published(), "N 5/")?;

    // Same dimensions/profile/encoded brush color do not identify the owner.
    // This rejects the old Available::read direct c.view().staged access.
    let (host_b, stale) = Host::open(input(&b, b_token, Some(&panel_a)));
    assert_eq!(atlas_index(stale.published()), None);
    assert!(host_b.current(input(&b, b_token, Some(&panel_a)), stale.published()));
    let (_, foreign_a) = Host::open(input(&a, a_token, Some(&panel_b)));
    assert_eq!(atlas_index(foreign_a.published()), None);

    // Suppressing stale evidence cannot discard the other panel's local
    // staged choice or write either brush/document.
    assert!(matches!(&panel_a.view().staged, Some(Selection::Atlas(c)) if c.notation == "N 0/"));
    assert!(matches!(&panel_b.view().staged, Some(Selection::Atlas(c)) if c.notation == "N 5/"));
    assert_eq!(authored(&a), a_before);
    assert_eq!(authored(&b), b_before);
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    Profile,
    PaintLayer,
    BrushColour,
}

fn change(s: &CanvasSession, edit: Edit) -> Result<(), String> {
    match edit {
        Edit::Profile => {
            assert!(s.set_new_profile("Display P3".to_owned()));
            assert_eq!(s.profile(), "Display P3");
        }
        Edit::PaintLayer => {
            let previous = paint_layer(s)?;
            let added = s.add_layer();
            assert_ne!(added, 0);
            assert_ne!(added, previous);
            assert_eq!(paint_layer(s)?, added);
        }
        Edit::BrushColour => {
            s.set_color(0.8, 0.1, 0.3);
            assert_eq!(s.color(), [0.8, 0.1, 0.3]);
        }
    }
    Ok(())
}

#[test]
fn current_profile_layer_and_brush_are_required_before_republish_or_fresh_open() -> Result<(), String> {
    for edit in [Edit::Profile, Edit::PaintLayer, Edit::BrushColour] {
        let s = CanvasSession::new(8, 8);
        assert!(s.set_new_profile("sRGB IEC61966-2.1".to_owned()));
        s.set_color(0.25, 0.5, 0.75);
        let mut panel = stage(&s, "N 5/")?;
        let (_owner, token) = owner(&s)?;
        let (mut host, mut port) = Host::open(input(&s, token, Some(&panel)));
        assert_atlas(port.published(), "N 5/")?;

        // Explicit actual user edit, not an invented generation change.
        change(&s, edit)?;
        assert!(!s.canvas_made());
        let changed = authored(&s);
        assert!(!host.current(input(&s, token, Some(&panel)), port.published()), "{edit:?}");
        let new = host.invalidate(input(&s, token, Some(&panel))).map_err(|e| format!("{e:?}"))?;
        assert!(port.acknowledge(new));
        assert_eq!(atlas_index(port.published()), None, "{edit:?}");

        let (_, freshly_opened) = Host::open(input(&s, token, Some(&panel)));
        assert_eq!(atlas_index(freshly_opened.published()), None, "{edit:?}");
        assert_eq!(panel.apply(&s, ColourIntent::Apply), Err(ColourError::ChangedOwner));
        assert!(matches!(&panel.view().staged, Some(Selection::Atlas(c)) if c.notation == "N 5/"));
        assert_eq!(authored(&s), changed);

        let current = stage(&s, "N 5/")?;
        let (_, reopened) = Host::open(input(&s, token, Some(&current)));
        assert_atlas(reopened.published(), "N 5/")?;
        assert_eq!(authored(&s), changed);
    }
    Ok(())
}

#[test]
fn stale_colour_source_invalidates_pending_region_request_without_touching_reference_or_brush() -> Result<(), String> {
    let s = CanvasSession::new(8, 8);
    s.set_color(0.25, 0.5, 0.75);
    set_reference(&s, [255, 255, 255, 255], [0, 0, 0, 255])?;
    let panel = stage(&s, "N 5/")?;
    let (_input_owner, token) = owner(&s)?;
    let (mut host, mut port) = Host::open(input(&s, token, Some(&panel)));
    port.request(reference_study())?;
    change(&s, Edit::BrushColour)?;
    let changed = authored(&s);
    let refused = poll(&mut host, input(&s, token, Some(&panel)), true)?;
    assert!(matches!(refused.result(), Some(Err(_))));
    assert_eq!(atlas_index(&refused), None);
    assert!(port.acknowledge(refused));
    assert!(!port.pending());
    assert_eq!(authored(&s), changed);

    let panel = stage(&s, "N 5/")?;
    let current = input(&s, token, Some(&panel));
    let reset = host.invalidate(current).map_err(|e| format!("{e:?}"))?;
    assert!(port.acknowledge(reset));
    port.request(reference_study())?;
    let fresh = poll(&mut host, current, true)?;
    assert!(host.current(current, &fresh));
    let Some(Ok(Reading::Regions { stamp, source_dimensions, sample })) = fresh.result() else {
        return Err("Actual reference study failed".into());
    };
    assert_eq!((stamp.source, *source_dimensions, sample.pixels), (ScientificSource::Reference(0), [2, 1], [2, 1]));
    // Independent endpoint oracle: opaque white relative linear Y=1,
    // opaque black Y=0. Compare sample coverage and whole split exactly.
    let (b, b_summary, delta) = sample.comparison.ok_or("No B region")?;
    assert_eq!((sample.a.0.x, sample.a.0.width, b.x, b.width), (0, 1, 1, 1));
    assert_eq!((sample.a.1.contrasts.weight, b_summary.contrasts.weight), (255, 255));
    assert_eq!((sample.a.1.contrasts.mean_luminance, b_summary.contrasts.mean_luminance), (1., 0.));
    assert_eq!(delta.delta_luminance, -1.);
    assert_atlas(&fresh, "N 5/")?;
    assert!(port.acknowledge(fresh));
    assert_eq!(authored(&s), changed);
    Ok(())
}

#[test]
fn inspector_replacement_revokes_same_session_same_counter_publication_without_mock_device_loss() -> Result<(), String>
{
    let s = CanvasSession::new(8, 8);
    set_reference(&s, [255; 4], [0, 0, 0, 255])?;
    let before = authored(&s);
    let (_input_owner, token) = owner(&s)?;
    let current = input(&s, token, None);
    let (mut retired, mut old_port) = Host::open(current);
    old_port.request(reference_study())?;
    let reading = poll(&mut retired, current, true)?;
    assert!(retired.current(current, &reading));
    assert!(matches!(reading.result(), Some(Ok(Reading::Regions { .. }))));
    assert!(old_port.acknowledge(reading.clone()));

    // This exercises the actual inspector incarnation boundary on an
    // unchanged real session. The connected owner MUST perform this
    // invalidation on actual renderer binding recreation; we do not
    // fabricate the device-loss event or claim GPU pixels here.
    let (mut replacement, mut port) = Host::open(current);
    assert!(!replacement.current(current, &reading));
    assert!(!port.acknowledge(reading.clone()));
    let reset = retired.invalidate(current).map_err(|e| format!("{e:?}"))?;
    assert!(!retired.current(current, &reading));
    assert!(!port.acknowledge(reset));
    port.request(reference_study())?;
    let later = poll(&mut replacement, current, true)?;
    assert!(replacement.current(current, &later));
    assert!(!old_port.acknowledge(later.clone()));
    assert!(port.acknowledge(later));
    assert_eq!(authored(&s), before);
    Ok(())
}

#[test]
fn unshown_real_core_has_no_spectral_cell_or_material_activation_evidence() -> Result<(), String> {
    let s = CanvasSession::new(8, 8);
    assert!(!s.canvas_made());
    let before = authored(&s);
    let material = s.material_custody_status();
    assert_eq!(material.kind, MaterialOwnerKind::Waiting);
    let brush = BrushPanel::read(&s);
    assert!(!brush.canvas_ready && !brush.spectral);
    assert!(brush.wet_label.is_none());
    assert!(s.wet_prepared_palette().is_none() && s.bound_wet_material_info().is_none());
    assert!(s.wet_optical_extent().is_none());
    assert!(s.capture_wet_optical_cell([0, 0]).is_err());

    let (_input_owner, token) = owner(&s)?;
    let (mut host, mut port): (Host, Port) =
        Host::open(Inputs { chosen_pixel: Some([0, 0]), ..input(&s, token, None) });
    assert!(port.published().available().extent.is_none());
    assert!(port.published().available().chosen_pixel.is_none());
    port.request(Study::Cell([0, 0]))?;
    let refused = poll(&mut host, input(&s, token, None), true)?;
    assert!(matches!(refused.result(), Some(Err(_))));
    assert!(port.acknowledge(refused));

    // Actual unshown activation is refused by the public shared core/panel.
    // There is no authorized test API here to forge a kind4 raw store.
    let relief = OILS.first().copied().ok_or("Missing actual oil preset")?;
    assert!(matches!(brush.apply(&s, BrushIntent::LiveOil(Some(relief))), Err(BrushError::OilRefused)));
    assert!(matches!(brush.apply(&s, BrushIntent::Wet(Some(Default::default()))), Err(BrushError::WetRefused)));
    assert_eq!(authored(&s), before);
    Ok(())
}

/// Explicit existing official data and an actual offscreen core adapter.
/// This is the valid prepared-source positive control, not a manufactured
/// malformed kind4 store, and must not be reported as a landed wet cell.
#[test]
#[ignore = "requires actual offscreen GPU and original local CIE D65 / 1931 2-degree CSV"]
fn prepared_spectral_source_blocks_legacy_modes_but_does_not_supply_a_captured_cell() -> Result<(), String> {
    use menrva_core::spectral_palette::Palette;
    use menrva_gpui_experiment::brush_panel::{WetPigment, WetSettings};

    let original = |key: &str| -> Result<Vec<u8>, String> {
        let file = std::env::var_os(key).ok_or_else(|| format!("Set {key} to original local official CSV"))?;
        std::fs::read(file).map_err(|e| e.to_string())
    };
    let palette = Arc::new(
        Palette::authored_four(&original("PROCRAFT_PIGMENT_D65_CSV")?, &original("PROCRAFT_PIGMENT_CMF_CSV")?)
            .map_err(|e| e.to_string())?,
    );
    let s = CanvasSession::new(64, 64);
    assert!(s.set_new_profile("sRGB IEC61966-2.1".to_owned()));
    assert!(s.prepare_offscreen(), "actual offscreen adapter required");
    let settings = WetSettings::default();
    assert!(s.set_bound_wet_material_settings(settings, Some(Arc::clone(&palette)), None));
    assert!(s.wet_prepared_palette().is_some_and(|p| p.id() == palette.id()));
    assert!(s.bound_wet_material_info().is_none());
    assert!(s.wet_optical_extent().is_none());
    assert!(s.capture_wet_optical_cell([0, 0]).is_err());

    let before = authored(&s);
    let panel = BrushPanel::read(&s);
    assert!(panel.canvas_ready && panel.spectral);
    let slot = WetPigment::ALL.iter().position(|p| *p == settings.material).ok_or("Actual slot")?;
    let pigment = palette.slots().get(slot).ok_or("Missing exact bound slot")?;
    assert_eq!(panel.wet_label, Some(format!("{} · {}", slot + 1, pigment.name())));
    let relief = OILS.first().copied().ok_or("No relief preset")?;
    assert!(matches!(panel.apply(&s, BrushIntent::LiveOil(Some(relief))), Err(BrushError::SpectralOwner)));
    assert!(matches!(panel.apply(&s, BrushIntent::Wet(Some(settings))), Err(BrushError::SpectralOwner)));

    let (_input_owner, token) = owner(&s)?;
    let (mut host, mut port) = Host::open(input(&s, token, None));
    assert!(port.published().available().extent.is_none());
    port.request(Study::Cell([0, 0]))?;
    let refused = poll(&mut host, input(&s, token, None), true)?;
    assert!(matches!(refused.result(), Some(Err(_))));
    assert!(port.acknowledge(refused));
    assert_eq!(authored(&s), before);
    Ok(())
}
