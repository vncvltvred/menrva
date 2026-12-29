//! Real desktop renderer/core owner, private kind4 store and Gallery review.
//! This opt-in test cannot pass on a machine with no GPU or absent original
//! CIE data. It does not qualify GPUI window routing, display or calibrated chemistry.
#![cfg(all(unix, feature = "native-viewport"))]

use menrva_core::{
    ArtworkStore, CanvasSession, PenSample, PointerKind, ThumbnailImage,
    material_status::MaterialOwnerKind,
    oil_curing::{Environment, Formulation, Medium, OilFamily},
    read_upright, saved_artwork_has_oil_store,
    spectral_palette::Palette,
    wet_material::{CureSettings, WetSettings},
    wet_optics::CapturedCell,
};
use menrva_engine::{native, profile::Profile};
use menrva_gpu::{Gpu, wgpu};
use menrva_gpui_experiment::{
    dispatch::{Progress, SessionToken},
    document_session::{
        DocumentSession, Error, History, HostWork, Leave, Next, PackageCopy, PackageTarget, Save, SaveResult, Stamp,
        Start,
    },
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

type Check<T = ()> = Result<T, String>;
const SIDE: u32 = 96;

fn detail(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

struct Scratch(PathBuf);
impl Scratch {
    fn create() -> Check<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "menrva-gpui-material-gallery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).map_err(detail)?;
        let result = Self(dir);
        fs::create_dir(result.0.join("open")).map_err(detail)?;
        Ok(result)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn original(key: &str) -> Check<Vec<u8>> {
    let path = std::env::var_os(key).ok_or_else(|| format!("Set {key} to the original documented CIE CSV"))?;
    fs::read(path).map_err(detail)
}

fn render(session: &CanvasSession, gpu: &Gpu) -> Check {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Real native material Gallery qualification"),
        size: wgpu::Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let before = session.frames_drawn();
    let _ = session.draw(
        &texture.create_view(&Default::default()),
        wgpu::TextureFormat::Rgba8UnormSrgb,
        (SIDE, SIDE),
        Profile::Srgb,
        Instant::now(),
    );
    gpu.wait().map_err(detail)?;
    assert!(session.frames_drawn() > before, "actual core rendered a frame");
    assert!(!gpu.is_lost() && gpu.errors() == 0);
    Ok(())
}

// Same desktop binding entry points used by SessionSource. The receiver of a
// weak frame source may only attach/draw/read. All authoring on a document in
// DocumentSession, including history, save and retirement, stays on that owner.
fn renderer_bind(doc: &DocumentSession, token: SessionToken, gpu: &Gpu) -> Check {
    let s = doc
        .frame_source(token)
        .map_err(detail)?
        .upgrade()
        .ok_or("Missing actual frame source")?;
    assert!(!s.canvas_made());
    s.use_gpu(gpu.clone());
    s.show_in(SIDE, SIDE);
    assert!(s.canvas_made());
    render(&s, gpu)
}

fn inspect(doc: &DocumentSession, token: SessionToken, gpu: &Gpu, at: [u32; 2]) -> Check<CapturedCell> {
    let s = doc
        .frame_source(token)
        .map_err(detail)?
        .upgrade()
        .ok_or("Missing actual frame source")?;
    render(&s, gpu)?;
    let status = s.material_custody_status();
    assert_eq!(status.kind, MaterialOwnerKind::BoundAged);
    assert!(!status.current_material_refused && !status.history_refused);
    assert_eq!(status.unavailable_layers, 0);
    assert_eq!(s.profile(), "sRGB IEC61966-2.1");
    let captured = s.capture_wet_optical_cell(at)?;
    assert!(s.wet_optical_capture_current(&captured));
    assert_eq!(status.revision, Some(captured.revision()));
    Ok(captured)
}

fn same_material(expected: &CapturedCell, actual: &CapturedCell) {
    assert_eq!(actual.at(), expected.at());
    assert_eq!(actual.extent(), expected.extent());
    assert_eq!(actual.layer(), expected.layer());
    assert_eq!(actual.revision(), expected.revision());
    assert_eq!(actual.palette().wire(), expected.palette().wire());
    assert_eq!(actual.cell(), expected.cell());
    assert_eq!(actual.age_clock(), expected.age_clock());
}

fn find_deposit(s: &CanvasSession) -> Check<CapturedCell> {
    // Finite deterministic region crossing the actual pen path. A missing
    // positive cell fails, never substitutes an ordinary/RGB fallback.
    for y in [40, 36, 44, 32, 48] {
        for x in [42, 34, 50, 26, 58] {
            let sample = s.capture_wet_optical_cell([x, y])?;
            if sample.cell().height() > 0 {
                return Ok(sample);
            }
        }
    }
    Err("Actual stylus stroke failed to deposit in the expected region".into())
}

fn retained_files(root: &Path) -> Check<BTreeMap<PathBuf, Vec<u8>>> {
    fn collect(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) -> Check {
        for entry in fs::read_dir(dir).map_err(detail)? {
            let entry = entry.map_err(detail)?;
            let path = entry.path();
            let kind = entry.file_type().map_err(detail)?;
            if kind.is_dir() {
                collect(base, &path, out)?;
            } else {
                assert!(kind.is_file(), "native fixture must contain regular files");
                out.insert(
                    path.strip_prefix(base).map_err(detail)?.to_owned(),
                    fs::read(path).map_err(detail)?,
                );
            }
        }
        Ok(())
    }
    let mut bytes = BTreeMap::new();
    collect(root, &root.join("layers"), &mut bytes)?;
    collect(root, &root.join("history"), &mut bytes)?;
    assert!(bytes.keys().any(|p| p.starts_with("history")));
    Ok(bytes)
}

fn store_bytes(files: &BTreeMap<PathBuf, Vec<u8>>, layer: u64) -> Check<&[u8]> {
    let name = PathBuf::from("layers").join(format!("{layer}.store"));
    let bytes = files.get(&name).ok_or("No native paint store")?;
    // Actual shipping PCSTORE/3, kind4, 96x96, seven planes. Header only;
    // the pinned native reader independently validates the whole store.
    assert_eq!(bytes.get(..8), Some(b"PCSTORE\0".as_slice()));
    let field = |offset: usize| -> Check<u32> {
        let word = bytes.get(offset..offset + 4).ok_or("Short native store header")?;
        Ok(u32::from_le_bytes(word.try_into().map_err(detail)?))
    };
    assert_eq!(
        (field(8)?, field(12)?, field(16)?, field(20)?, field(32)?),
        (3, 4, SIDE, SIDE, 7)
    );
    Ok(bytes)
}

// Native layer PNGs are premultiplied RGBA8 and may omit clear bottom/right
// pixels (shipping project::layer_file_bytes). Restore only that documented
// transparent padding; never resize or unpremultiply the source witness.
fn top_left_layer_pixels(packed: &[u8], width: u32, height: u32) -> Check<Vec<u8>> {
    if width == 0 || height == 0 || width > SIDE || height > SIDE {
        return Err("Invalid saved native layer extent".into());
    }
    let row = width as usize * 4;
    if packed.len() != row * height as usize {
        return Err("Invalid saved native layer byte count".into());
    }
    let canvas_row = SIDE as usize * 4;
    let mut full = vec![0; canvas_row * SIDE as usize];
    for (to, from) in full.chunks_exact_mut(canvas_row).zip(packed.chunks_exact(row)) {
        to.get_mut(..row)
            .ok_or("Native row exceeds canvas")?
            .copy_from_slice(from);
    }
    Ok(full)
}

#[test]
fn native_pixel_witness_pads_only_clear_right_and_bottom() -> Check {
    let packed = [1, 2, 3, 4, 10, 20, 30, 40, 5, 6, 7, 8, 50, 60, 70, 80];
    let full = top_left_layer_pixels(&packed, 2, 2)?;
    let stride = SIDE as usize * 4;
    assert_eq!(full.len(), stride * SIDE as usize);
    assert_eq!(full.get(..8), packed.get(..8));
    assert_eq!(full.get(stride..stride + 8), packed.get(8..));
    assert!(full.get(8..stride).ok_or("Right padding")?.iter().all(|b| *b == 0));
    assert!(full.get(stride + 8..).ok_or("Bottom padding")?.iter().all(|b| *b == 0));
    assert!(top_left_layer_pixels(&packed, SIDE + 1, 1).is_err());
    assert!(top_left_layer_pixels(&packed, 0, 2).is_err());
    assert!(top_left_layer_pixels(&packed, 2, 3).is_err());
    Ok(())
}

fn layer_pixel_witness(files: &BTreeMap<PathBuf, Vec<u8>>, layer: u64) -> Check<Vec<u8>> {
    let path = PathBuf::from("layers").join(format!("{layer}.png"));
    let bytes = files.get(&path).ok_or("No saved native layer PNG")?;
    let image = read_upright(bytes).map_err(detail)?;
    let rgba = image.as_rgba8().ok_or("Native saved PNG must be RGBA8")?;
    let full = top_left_layer_pixels(rgba.as_raw(), rgba.width(), rgba.height())?;
    assert!(
        full.chunks_exact(4).any(|p| p.get(3).is_some_and(|a| *a > 0)),
        "The independent native source layer must contain actual nonblank paint"
    );
    assert!(
        full.chunks_exact(4).any(|p| p.get(3) == Some(&0)),
        "The synthetic painted source must also contain actual transparent space"
    );
    Ok(full)
}

fn composite_witness(session: &CanvasSession) -> Check<ThumbnailImage> {
    // Whole actual premultiplied composite, not a screen/ICC-calibrated image.
    // This square 96x96 source fits the exact requested SIDE without scaling.
    let picture = session.canvas_thumbnail(SIDE).ok_or("No actual composite readback")?;
    assert_eq!((picture.width, picture.height), (SIDE, SIDE));
    assert_eq!(picture.rgba.len(), SIDE as usize * SIDE as usize * 4);
    let first = picture.rgba.get(..4).ok_or("No actual first pixel")?;
    assert!(
        picture.rgba.chunks_exact(4).any(|p| p != first),
        "A uniformly blank composite cannot qualify paint fidelity"
    );
    Ok(picture)
}

fn retire(doc: &mut DocumentSession, token: SessionToken) -> Check<Stamp> {
    doc.begin_retirement(token).map_err(detail)?;
    assert_eq!(doc.advance(token).map_err(detail)?, Progress::Executed);
    doc.finish_retirement(token).map_err(detail)
}

#[test]
#[ignore = "requires actual desktop-capable offscreen GPU, original CIE D65/1931 CSV, and serial GPU owner"]
fn native_aged_material_history_survives_gallery_reopen_but_not_compatible_copy() -> Check {
    let scratch = Scratch::create()?;
    let gallery = scratch.0.join("gallery");
    let store = ArtworkStore::open(gallery.to_str().ok_or("Gallery path")?.to_owned());
    let gpu = Gpu::headless().map_err(detail)?;
    let palette = Arc::new(
        Palette::authored_four(
            &original("PROCRAFT_PIGMENT_D65_CSV")?,
            &original("PROCRAFT_PIGMENT_CMF_CSV")?,
        )
        .map_err(detail)?,
    );

    // Seed an independently owned genuine native artwork, as desktop does.
    let source = CanvasSession::new(SIDE, SIDE);
    assert!(source.set_new_profile("sRGB IEC61966-2.1".to_owned()));
    source.use_gpu(gpu.clone());
    source.show_in(SIDE, SIDE);
    render(&source, &gpu)?;
    source.set_brush_size(0.19);
    source.set_brush_opacity(0.8);
    source.set_color(0.2, 0.8, 0.3);
    let settings = WetSettings {
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let cure = CureSettings {
        formulation: Formulation {
            oil: OilFamily::LinseedLike,
            medium: Medium::VolatileBearing,
        },
        depth: 0.5,
        initial_oxygen: 0.,
        conditioning: 0.5,
    };
    assert!(source.set_bound_wet_material_settings(settings, Some(Arc::clone(&palette)), Some(cure)));
    let sample = |i: u32| PenSample {
        x: 25. + 34. * i as f32 / 12.,
        y: 40.,
        pressure: 0.85,
        tilt: 0.45,
        orientation: 0.65,
        roll: 0.,
        time_ms: 100. + f64::from(i) * 5.,
    };
    source.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    source.stroke_add((1..12).map(sample).collect());
    source.stroke_end(vec![sample(12)]);
    render(&source, &gpu)?;
    let fresh = find_deposit(&source)?;
    assert_eq!(fresh.age_clock(), Some(0));
    assert_eq!(fresh.palette().wire(), palette.wire());
    let environment = Environment::new_independent(20., 0.95, 1., 0., 1., 0.).map_err(detail)?;
    assert!(source.advance_bound_wet_material(environment, 576));
    render(&source, &gpu)?;
    let aged = source.capture_wet_optical_cell(fresh.at())?;
    assert_eq!(aged.age_clock(), Some(576));
    assert_eq!(aged.revision(), fresh.revision() + 1);
    assert_eq!(aged.cell(), fresh.cell());

    let dest = store
        .capture_new_artwork_destination(None)
        .ok_or("Actual Gallery destination")?;
    let reservation = store.reserve_new_artwork_for_import(dest).map_err(detail)?;
    let dir = store
        .reserved_new_artwork_path(Arc::clone(&reservation))
        .ok_or("Reserved exact member")?;
    assert!(source.save_if_idle(dir.clone()).map_err(detail)?);
    let review = store
        .capture_reserved_import_open(reservation)
        .ok_or("No exact native publication")?;
    assert_eq!(review.artwork().dir, dir);
    assert!(store.mobile_open_current(Arc::clone(&review)));
    assert!(saved_artwork_has_oil_store(&dir));
    source.release_canvas();
    drop(source);
    let persisted = retained_files(Path::new(&dir))?;
    let expected_store = store_bytes(&persisted, aged.layer())?;
    let expected_pixels = layer_pixel_witness(&persisted, aged.layer())?;

    // The reviewed native route retains Gallery binding. This is not package import.
    let mut doc =
        DocumentSession::new(Arc::clone(&store), scratch.0.join("open"), 8, 16, Start::Open(review)).map_err(detail)?;
    let token = doc.token().ok_or("Native token")?;
    let state = doc.snapshot(token).map_err(detail)?;
    assert!(state.private_material && !state.dirty);
    assert_eq!(state.directory.as_deref(), Some(dir.as_str()));
    renderer_bind(&doc, token, &gpu)?;
    same_material(&aged, &inspect(&doc, token, &gpu, aged.at())?);
    let state = doc.snapshot(token).map_err(detail)?;
    assert!(state.can_undo && !state.can_redo);

    let undo_age = doc.history(state.stamp, History::Undo).map_err(detail)?;
    same_material(&fresh, &inspect(&doc, token, &gpu, fresh.at())?);
    let undo_pen = doc.history(undo_age.after, History::Undo).map_err(detail)?;
    {
        let s = doc
            .frame_source(token)
            .map_err(detail)?
            .upgrade()
            .ok_or("Native frame source")?;
        render(&s, &gpu)?;
        assert_eq!(s.material_custody_status().kind, MaterialOwnerKind::Ordinary);
        assert!(s.capture_wet_optical_cell(fresh.at()).is_err());
    }
    let redone = doc.history(undo_pen.after, History::Redo).map_err(detail)?;
    same_material(&fresh, &inspect(&doc, token, &gpu, fresh.at())?);
    let redone = doc.history(redone.after, History::Redo).map_err(detail)?;
    same_material(&aged, &inspect(&doc, token, &gpu, aged.at())?);
    let state = doc.snapshot(token).map_err(detail)?;
    assert_eq!(state.stamp, redone.after);
    assert!(state.dirty && state.private_material);
    let before_copy = {
        let s = doc
            .frame_source(token)
            .map_err(detail)?
            .upgrade()
            .ok_or("Native composite source")?;
        composite_witness(&s)?
    };

    // Copy authorization is independent of native save/close authority.
    let copy = scratch.0.join("compatible.procraft");
    let choice = |material_copy_confirmed| PackageCopy {
        target: PackageTarget::Create(copy.clone()),
        seed: 41,
        time_lapse: None,
        material_copy_confirmed,
    };
    assert!(matches!(
        doc.save_package(state.stamp, Some(choice(false)), HostWork::Settled),
        Err(Error::MaterialConfirmationRequired)
    ));
    assert!(!copy.exists());
    assert_eq!(doc.snapshot(token).map_err(detail)?.stamp, state.stamp);
    let receipt = doc
        .save_package(state.stamp, Some(choice(true)), HostWork::Settled)
        .map_err(detail)?
        .ok_or("Expected actual compatible copy")?;
    assert_eq!(receipt.path, copy);
    assert!(doc.snapshot(token).map_err(detail)?.dirty);
    let package_bytes = fs::read(&copy).map_err(detail)?;
    // The shipping native package decoder exposes the actual premultiplied
    // paint payload; choose its actual sole paint layer, not the old ID
    // (compatible export re-seeds document layer IDs).
    let decoded = native::read(&package_bytes).map_err(detail)?;
    let mut paints = decoded.document.colour_layer_ids();
    let package_layer = paints.next().ok_or("Missing compatible paint layer")?;
    assert!(
        paints.next().is_none(),
        "The single-paint-layer fixture must remain single"
    );
    assert_eq!(package_layer, decoded.document.current());
    let mut matches = decoded.pixels.iter().filter(|(layer, _)| *layer == package_layer);
    let (_, pixels) = matches.next().ok_or("Missing compatible paint pixels")?;
    assert!(matches.next().is_none());
    assert_eq!(
        pixels.as_slice(),
        expected_pixels.as_slice(),
        "Exact visible premultiplied layer bytes"
    );

    // Save As through native owner; compare complete persisted private store,
    // including all seven plane payloads, palette, chronological book and digests.
    let other = store
        .capture_new_artwork_destination(None)
        .ok_or("New native destination")?;
    let SaveResult::Saved { directory, stamp } = doc
        .save(receipt.stamp, Save::As(other), HostWork::Settled)
        .map_err(detail)?
    else {
        return Err("Native Save As was not completed".into());
    };
    assert_ne!(directory, dir);
    let saved = retained_files(Path::new(&directory))?;
    assert_eq!(store_bytes(&saved, aged.layer())?, expected_store);
    assert_eq!(layer_pixel_witness(&saved, aged.layer())?, expected_pixels);
    assert_eq!(retained_files(Path::new(&dir))?, persisted);
    let state = doc.snapshot(token).map_err(detail)?;
    assert_eq!(state.stamp, stamp);
    assert!(!state.dirty && state.private_material);

    let reviewed = retire(&mut doc, token)?;
    let imported = doc
        .commit(
            reviewed,
            Leave::OnlyIfClean,
            Next::Replace(Start::ImportPackage(copy.clone())),
            HostWork::Settled,
        )
        .map_err(detail)?
        .ok_or("Compatible import token")?;
    let state = doc.snapshot(imported).map_err(detail)?;
    assert!(state.dirty && !state.private_material && state.directory.is_none());
    assert_eq!((state.width, state.height), (SIDE, SIDE));
    assert_eq!(state.current_layer.as_ref().map(|(id, _)| *id), Some(package_layer.0));
    renderer_bind(&doc, imported, &gpu)?;
    {
        let s = doc
            .frame_source(imported)
            .map_err(detail)?
            .upgrade()
            .ok_or("Compatible frame source")?;
        assert_eq!(s.profile(), "sRGB IEC61966-2.1");
        assert_eq!(s.material_custody_status().kind, MaterialOwnerKind::Ordinary);
        assert!(s.capture_wet_optical_cell(aged.at()).is_err());
        assert_eq!(
            composite_witness(&s)?,
            before_copy,
            "Exact compatible composite after actual rebind"
        );
    }
    assert!(!doc.snapshot(imported).map_err(detail)?.can_undo);
    let reviewed = retire(&mut doc, imported)?;
    assert_eq!(
        doc.commit(reviewed, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)
            .map_err(detail)?,
        None
    );
    assert_eq!(fs::read(&copy).map_err(detail)?, package_bytes);
    assert_eq!(retained_files(Path::new(&dir))?, persisted);
    assert!(!gpu.is_lost() && gpu.errors() == 0);
    Ok(())
}
