//! Read-only native boundary for the detached Spectral Strata Study. Reuse
//! actual selected kind4 store custody, not the draft, brush, or ordinary RGB.

use super::*;
use crate::wet_optics::{CapturedCell, Identity};

/// Cheap live source identity. This does not read pixels or decode the palette
/// or age book. Read-only selection may inspect locked/hidden paint, but an
/// active editor or queued real stroke isn't a settled data capture.
fn stamp(st: &State, at: [u32; 2]) -> Result<Identity, String> {
    if st.wet_pending.is_some()
        || st.stroke.is_some()
        || st.scene.is_some()
        || st.pad_strokes.is_some()
        || st.plugin_artwork.is_some()
        || st.adjusting
        || st.pencil
        || st.transform.is_some()
        || st.shape.is_some()
        || st.filling.is_some()
    {
        return Err("Lift the pen and close active editors before capturing a settled 2D material cell.".into());
    }
    if !crate::layer_store::oil_encoding(&st.doc) {
        return Err("The spectral strata study requires the actual built-in sRGB material owner.".into());
    }
    let layer = st.doc.current();
    if st.doc.layer(layer).is_none_or(|l| l.kind != menrva_engine::document::LayerKind::Paint || l.drawn_from_data()) {
        return Err("Select an actual spectral Wet Material paint layer.".into());
    }
    let canvas = st.canvas.as_ref().ok_or("Wait until the actual canvas is ready.")?;
    let gpu = st.gpu.as_ref().ok_or("Wait until the native GPU is ready.")?;
    if gpu.is_lost() || canvas.has_stroke() || canvas.lays_over_frames() {
        return Err("Let the actual native drawing queue settle before capturing.".into());
    }
    let (w, h) = canvas.size();
    if w != st.doc.width() || h != st.doc.height() || w > 1024 || h > 1024 {
        return Err("This study is bounded to the actual 1024-pixel 2D material owner.".into());
    }
    let extent = planes::Extent::new(w, h).map_err(|_| "Invalid actual material extent.")?;
    planes::Rect::new(extent, at[0], at[1], 1, 1).map_err(|_| "Choose a pixel inside the actual material layer.")?;
    let no_owner =
        "No current kind4 spectral Wet Material owner. Ordinary RGB and legacy material cannot supply spectra.";
    let stored = canvas
        .store(layer)
        .filter(|s| s.kind == STORE_OIL_BOUND && s.planes.len() == planes::PLANES)
        .ok_or(no_owner)?;
    let binding = stored.material.as_ref().ok_or("Missing actual immutable palette binding.")?;
    let source: &[LayerId; 7] = stored.planes.as_slice().try_into().map_err(|_| no_owner)?;
    let versions = source.map(|id| (id, canvas.layer_version(id)));
    Ok(Identity {
        canvas: canvas.id(),
        layer,
        version: canvas.layer_version(layer),
        revision: binding.revision(),
        binding: binding.receipt_id(),
        planes: versions,
        extent: [w, h],
        at,
    })
}

impl CanvasSession {
    /// Native UI enablement and coordinate limits; no readback or mutation.
    pub fn wet_optical_extent(&self) -> Option<[u32; 2]> {
        let st = self.shared.lock();
        stamp(&st, [0, 0]).ok().map(|v| v.extent)
    }

    /// True only if the selected, settled actual owner and every private
    /// version still match this detached capture. This is not a fresh GPU
    /// read, and never authorizes reusing an old capture for a material edit.
    pub fn wet_optical_capture_current(&self, capture: &CapturedCell) -> bool {
        let st = self.shared.lock();
        stamp(&st, capture.at()).is_ok_and(|v| v == capture.identity)
    }

    /// Capture exactly one cell from an actual native kind4 material store.
    /// Do not finish/flush a stroke, create a cache on the document, read
    /// the visible composite or consult a prepared replacement palette.
    pub fn capture_wet_optical_cell(&self, at: [u32; 2]) -> Result<CapturedCell, String> {
        // One lock for the real selected layer, exact immutable descriptor,
        // all plane versions and the seven pixel reads. Expensive detached
        // cohort parsing/model work happens after releasing the State lock.
        let (identity, binding, palette, rect, raw) = {
            let st = self.shared.lock();
            let identity = stamp(&st, at)?;
            let canvas = st.canvas.as_ref().ok_or("No native canvas.")?;
            let gpu = st.gpu.as_ref().ok_or("No native GPU.")?;
            if canvas.stores().iter().any(|(id, s)| *id != identity.layer && is_oil_kind(s.kind)) {
                return Err("Only the single admitted material owner can be captured.".into());
            }
            let binding = owner_binding(canvas, identity.layer)?.ok_or("No actual material binding.")?;
            let palette = admitted_palette(&st, &binding, None)?;
            let extent = planes::Extent::new(identity.extent[0], identity.extent[1])
                .map_err(|_| "Invalid actual material extent.")?;
            let rect = planes::Rect::new(extent, at[0], at[1], 1, 1).map_err(|_| "Invalid actual material pixel.")?;
            let source = canvas
                .read_bound_oil_material_region(gpu, identity.layer, native_rect(rect), &binding)
                .map_err(|e| format!("Exact native material read refused: {e}"))?;
            let raw: planes::RawPlanes =
                source.planes().to_vec().try_into().map_err(|_| "Incomplete actual material sample.")?;
            (identity, binding, palette, rect, raw)
        };
        let region = planes::Region::new(rect, raw).map_err(|e| format!("Invalid raw material cell: {e:?}"))?;
        let cell = region
            .film()
            .map_err(|e| format!("Material cell decode refused: {e:?}"))?
            .cell(0, 0)
            .ok_or("Missing actual material cell.")?;
        let clock = if let Some(cohorts) = binding.cohorts() {
            let extent = planes::Extent::new(identity.extent[0], identity.extent[1])
                .map_err(|_| "Invalid chronological extent.")?;
            let expected = planes::Owner::new(identity.layer.0, identity.revision, extent, planes::PALETTE_LAYOUT)
                .map_err(|e| format!("Age-book owner refused: {e:?}"))?;
            let bytes = cohorts.bytes().ok_or("Unresolved actual age book.")?;
            let book = Book::decode(bytes).map_err(|e| format!("Canonical age book refused: {e:?}"))?;
            if book.owner() != expected
                || book.projection(rect).map_err(|e| format!("Age cell projection refused: {e:?}"))?.planes()
                    != region.planes()
            {
                return Err("Actual sampled cell does not match the exact retained age book.".into());
            }
            // This checks the selected cell, not a full-image audit. All
            // actual stores are still independently validated at admission
            // and before their real mutations by the existing owners.
            Some(book.clock())
        } else {
            None
        };
        Ok(CapturedCell { identity, palette, cell, clock })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        oil_render::spectral_fixture_pair,
        pigment_mixture as mix,
        wet_optics::{Study, TransmissiveBacking},
    };

    #[derive(Debug, PartialEq)]
    struct Snapshot {
        visible: Vec<u8>,
        raw: Vec<Vec<u8>>,
        binding: MaterialBinding,
        version: u64,
        plane_versions: Vec<u64>,
        steps: u64,
    }

    #[test]
    #[ignore = "requires native GPU and original local CIE D65 and CIE1931 CSVs via existing PROCRAFT_PIGMENT fixtures"]
    fn actual_kind4_wet_strata_capture_native_untouched_and_stale() {
        let [palette, _] = spectral_fixture_pair();
        for aged in [false, true] {
            let s = crate::tests::session(96, 96).expect("actual GPU needed for spectral strata");
            assert!(s.capture_wet_optical_cell([48, 48]).is_err(), "empty RGB canvas is not an optical owner");
            assert!(s.wet_optical_extent().is_none());
            s.set_brush_size(0.19);
            s.set_brush_opacity(0.8);
            s.set_color(0.2, 0.8, 0.3);
            let settings = WetSettings {
                stroke_load: 2_000_000,
                binder_share: 256,
                drag: 0,
                leveling: 0,
                viscosity: 0,
                pickup: 0,
                deposit: t::ONE,
                ..WetSettings::default()
            };
            assert!(s.set_bound_wet_material_settings(
                settings,
                Some(palette.clone()),
                aged.then_some(CureSettings::default())
            ));
            assert!(s.capture_wet_optical_cell([48, 48]).is_err(), "preparing mode cannot mint spectra or material");
            let sample = |i: u32| PenSample {
                x: 25. + 34. * i as f32 / 12.,
                y: 40.,
                pressure: 0.85,
                tilt: 0.4,
                orientation: 0.6,
                roll: 0.,
                time_ms: 100. + f64::from(i) * 4.,
            };
            s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
            assert!(s.capture_wet_optical_cell([48, 40]).is_err(), "capture must not finish an actual pen");
            s.stroke_add((1..12).map(sample).collect());
            s.stroke_end(vec![sample(12)]);
            let snapshot = || {
                let mut st = s.shared.lock();
                let st = &mut *st;
                let layer = st.doc.current();
                let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
                canvas.render_finished(gpu, &mut st.doc);
                let store = canvas.store(layer).unwrap();
                Snapshot {
                    visible: canvas.read_layer(gpu, layer).unwrap(),
                    raw: store.planes.iter().map(|id| canvas.read_layer(gpu, *id).unwrap()).collect(),
                    binding: store.material.clone().unwrap(),
                    version: canvas.layer_version(layer),
                    plane_versions: store.planes.iter().map(|id| canvas.layer_version(*id)).collect(),
                    steps: canvas.steps_made(),
                }
            };
            let colour = s.color();
            let brush = s.current_brush();
            let before = snapshot();
            let info = s.info();
            let layers = s.layers();
            let edits = s.edits();
            let extent = planes::Extent::new(96, 96).unwrap();
            let region =
                planes::extract(extent, planes::Rect::new(extent, 0, 0, 96, 96).unwrap(), &before.raw).unwrap();
            let film = region.film().unwrap();
            let (index, cell) = film.cells().iter().copied().enumerate().max_by_key(|(_, c)| c.height()).unwrap();
            assert!(cell.height() > 0, "actual pen deposits real retained stock");
            let at = [(index % 96) as u32, (index / 96) as u32];
            assert_eq!(s.wet_optical_extent(), Some([96, 96]));
            assert!(s.capture_wet_optical_cell([96, 0]).is_err());
            let capture = s.capture_wet_optical_cell(at).unwrap();
            assert!(s.wet_optical_capture_current(&capture));
            assert_eq!(capture.cell(), cell);
            assert_eq!(capture.palette().wire(), palette.wire());
            assert_eq!(capture.revision(), before.binding.revision());
            assert_eq!(capture.age_clock().is_some(), aged);
            let extra = [0, 2048, 0, 0, 1024];
            let study = capture.study(extra, 0.75).unwrap();
            assert!(study.actual.thickness > 0.);
            let unadded = capture.study([0; 5], 0.75).unwrap();
            for i in 0..mix::N {
                assert!((unadded.above.reflectance[i] - unadded.only.reflectance[i]).abs() <= 1e-11);
                assert!((unadded.below.reflectance[i] - unadded.only.reflectance[i]).abs() <= 1e-11);
            }
            let check = |study: &Study| {
                for row in [&study.only, &study.above, &study.below] {
                    for i in 0..mix::N {
                        assert!(
                            (row.reflectance[i]
                                + row.captured_absorption[i]
                                + row.added_absorption[i]
                                + row.backing_absorption[i]
                                - 1.)
                                .abs()
                                <= 2e-12
                        );
                    }
                }
            };
            check(&study);
            // Same captured finite pigment/binder quantities and immutable
            // coefficients. Independent terminal transmittance partitions
            // ground nonreturn; it never changes reflected film solution.
            let terminal = TransmissiveBacking::new(0.3, 0.4).unwrap();
            let transmitted = capture.study_transmission(extra, terminal).unwrap();
            let opaque = capture.study(extra, 0.3).unwrap();
            let neutral = capture.study_transmission(extra, TransmissiveBacking::new(0.3, 0.).unwrap()).unwrap();
            assert_eq!(transmitted.actual, opaque.actual);
            assert_eq!(transmitted.added, opaque.added);
            assert_eq!(transmitted.added_stock, extra);
            assert_eq!(transmitted.backing, terminal);
            for (open, old, closed) in [
                (&transmitted.only, &opaque.only, &neutral.only),
                (&transmitted.above, &opaque.above, &neutral.above),
                (&transmitted.below, &opaque.below, &neutral.below),
            ] {
                assert_eq!(open.reflectance, old.reflectance);
                assert_eq!(open.captured_absorption, old.captured_absorption);
                assert_eq!(open.added_absorption, old.added_absorption);
                assert_eq!(open.reflected_display, old.display);
                assert_eq!(closed.reflectance, old.reflectance);
                assert_eq!(closed.backing_absorption, old.backing_absorption);
                assert_eq!(closed.transmission, [0.; mix::N]);
                assert_eq!(&closed.relative_y[..4], &old.relative_y[..]);
                assert_eq!(closed.relative_y[4], 0.);
                assert!(open.transmission.iter().any(|&t| t > 0.));
                assert!((open.relative_y.iter().sum::<f64>() - 100.).abs() < 1e-8);
                for i in 0..mix::N {
                    assert!(
                        (open.transmission[i] + open.backing_absorption[i] - old.backing_absorption[i]).abs() <= 2e-12
                    );
                    assert!(
                        (open.reflectance[i]
                            + open.captured_absorption[i]
                            + open.added_absorption[i]
                            + open.backing_absorption[i]
                            + open.transmission[i]
                            - 1.)
                            .abs()
                            <= 2e-12
                    );
                }
            }
            // An actually empty *retained spectral* cell has no film
            // inventory; it must not turn open rear transmission into
            // absorption or invent pigment/binder/age at that pixel.
            let empty_capture = s.capture_wet_optical_cell([95, 95]).unwrap();
            assert_eq!(empty_capture.cell().height(), 0);
            let empty = empty_capture.study_transmission([0; 5], terminal).unwrap();
            assert_eq!(empty.actual.thickness, 0.);
            assert_eq!(empty.only.reflectance, [0.3; mix::N]);
            assert_eq!(empty.only.transmission, [0.4; mix::N]);
            assert_eq!(empty.only.captured_absorption, [0.; mix::N]);
            assert_eq!(empty.only.added_absorption, [0.; mix::N]);
            assert_eq!(empty.only.backing_absorption, [terminal.absorption(); mix::N]);
            assert_eq!(empty.above, empty.only);
            assert_eq!(empty.below, empty.only);
            // Positive finite transparent binder has its own declared
            // stock and optical thickness even when every optical share
            // equals the empty film. Transmission is not inventory.
            let binder_stock = [0, 0, 0, 0, 65535];
            let binder = empty_capture.study_transmission(binder_stock, terminal).unwrap();
            assert_eq!(binder.added_stock, binder_stock);
            assert!(binder.added.thickness > 0.);
            assert_eq!(binder.added.transmission, [1.; mix::N]);
            assert_eq!(binder.above, empty.only);
            assert_eq!(binder.below, empty.only);
            assert!(capture.study_transmission([65535, 1, 0, 0, 0], terminal).is_err());
            assert!(capture.study([65535, 1, 0, 0, 0], 0.75).is_err());
            assert!(capture.study(extra, f64::NAN).is_err());
            assert_eq!(snapshot(), before, "no visible, private, metadata, revision or undo mutation");
            assert_eq!(s.color(), colour);
            assert_eq!(s.current_brush(), brush);
            assert_eq!(s.layers(), layers);
            assert_eq!(s.edits(), edits);
            let after = s.info();
            assert_eq!(
                (after.revision, after.can_undo, after.can_redo, after.tool, after.size, after.opacity),
                (info.revision, info.can_undo, info.can_redo, info.tool, info.size, info.opacity)
            );
            assert!(s.undo().is_some());
            {
                let mut st = s.shared.lock();
                let st = &mut *st;
                let layer = st.doc.current();
                let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
                canvas.render_finished(gpu, &mut st.doc);
                assert!(canvas.store(layer).is_none());
            }
            assert!(!s.wet_optical_capture_current(&capture));
            assert!(s.capture_wet_optical_cell(at).is_err());
            assert_eq!(capture.study(extra, 0.75).unwrap(), study, "frozen study remains exact after undo");
            assert_eq!(capture.study_transmission(extra, terminal).unwrap(), transmitted);
            assert!(s.redo().is_some());
            let _ = snapshot();
            let restored = s.capture_wet_optical_cell(at).unwrap();
            assert_eq!(restored.cell(), cell);
            assert_eq!(restored.study(extra, 0.75).unwrap(), study);
            assert_eq!(restored.study_transmission(extra, terminal).unwrap(), transmitted);
            assert!(s.wet_optical_capture_current(&restored));
            assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
        }
        eprintln!(
            "WET STRATA NATIVE CAPTURE EXECUTED actual palette-only and age-bound plane pixels, unchanged native custody, undo/redo"
        );
    }
}
