//! Optional actual desktop screenshot witness. Uses a fresh in-memory artwork
//! with an original synthetic landscape study, native workspace picker and
//! canvas + egui renderer. No real user file, profile or workspace store.
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
use procraft_gpu::wgpu;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (1360, 830);
const ART: (u32, u32) = (960, 640);
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn shade(a: [f32; 3], b: [f32; 3], t: f32, grain: f32) -> image::Rgba<u8> {
    let rgb =
        std::array::from_fn::<u8, 3, _>(|i| ((a[i] + (b[i] - a[i]) * t.clamp(0., 1.) + grain).clamp(0., 255.)) as u8);
    let [r, g, b] = rgb;
    image::Rgba([r, g, b, 255])
}
fn grain(x: u32, y: u32) -> f32 {
    let h = x.wrapping_mul(0x45d9f3b) ^ y.wrapping_mul(0x119de1f3);
    ((h ^ (h >> 16)) % 100) as f32 / 100. * 6. - 3.
}
fn layer(session: &CanvasSession, name: &str, pixels: image::RgbaImage) {
    let (width, height) = pixels.dimensions();
    let id = session
        .insert_image(procraft_core::ThumbnailImage { width, height, rgba: pixels.into_raw() }, false)
        .expect("actual native imported study layer");
    assert!(session.rename_layer(id, name.to_owned()));
}
fn study(session: &CanvasSession) {
    // Original bounded geometric dusk study for this test, not a supplied
    // painting or externally fetched asset. Each group is an actual layer.
    let sky = image::RgbaImage::from_fn(ART.0, ART.1, |x, y| {
        let (u, v) = (x as f32 / ART.0 as f32, y as f32 / ART.1 as f32);
        let n = grain(x, y);
        let disc = ((u - 0.69).powi(2) + (v - 0.247).powi(2) * 0.444).sqrt();
        if disc < 0.059 {
            shade([224., 166., 103.], [250., 212., 143.], v * 1.2, n)
        } else {
            shade([46., 49., 67.], [205., 132., 100.], (v / 0.64).clamp(0., 1.).sqrt(), n)
        }
    });
    layer(session, "Dusk · sky and light", sky);
    let forms = image::RgbaImage::from_fn(ART.0, ART.1, |x, y| {
        let (u, v) = (x as f32 / ART.0 as f32, y as f32 / ART.1 as f32);
        let n = grain(x, y);
        let far = 0.43 + 0.08 * (u * 9.7 + 0.4).sin() + 0.035 * (u * 28.).sin();
        let near = 0.53 + 0.087 * (u * 6.8 - 0.6).cos() + 0.033 * (u * 19. + 1.).sin();
        if v >= near {
            shade([52., 57., 72.], [65., 62., 70.], (v - near) * 8., n)
        } else if v >= far {
            shade([114., 84., 94.], [135., 103., 102.], (v - far) * 3., n)
        } else {
            image::Rgba([0, 0, 0, 0])
        }
    });
    layer(session, "Distant forms", forms);
    let water = image::RgbaImage::from_fn(ART.0, ART.1, |x, y| {
        let (u, v) = (x as f32 / ART.0 as f32, y as f32 / ART.1 as f32);
        let n = grain(x, y);
        let shore = 0.61 + 0.025 * (u * 9.).sin();
        if v < shore {
            return image::Rgba([0, 0, 0, 0]);
        }
        let bank = 0.92 - 0.19 * (1. - u).powi(2) + 0.025 * (u * 22.).sin();
        if v > bank {
            return shade([32., 43., 50.], [50., 61., 59.], u, n);
        }
        let band = ((v * 125.).sin() * 0.5 + 0.5).powi(5);
        let reflected = (1. - ((u - 0.69).abs() / (0.08 + (v - shore) * 0.49))).clamp(0., 1.) * band;
        let base = shade([58., 72., 80.], [39., 63., 69.], (v - shore) / 0.39, n);
        let [r, g, b, _] = base.0;
        shade([f32::from(r), f32::from(g), f32::from(b)], [198., 134., 94.], reflected * 0.78, n)
    });
    layer(session, "Water and foreground", water);
}
struct Shot {
    gpu: procraft_gpu::Gpu,
    ctx: egui::Context,
    ui: Interface,
    input: Input,
    session: Arc<CanvasSession>,
    renderer: egui_wgpu::Renderer,
    target: wgpu::Texture,
    time: f64,
}
impl Shot {
    fn new() -> Self {
        let gpu = procraft_gpu::Gpu::headless().expect("actual headless renderer for workspace screenshot");
        let session = CanvasSession::new(ART.0, ART.1);
        session.set_display_scale(1.0);
        session.use_gpu(gpu.clone());
        session.show_in(SIZE.0, SIZE.1);
        study(&session);
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        // with_prefs uses a fresh in-memory workspace store, unlike the app's
        // disk-loading constructor. The test never imports real user prefs.
        let mut ui = Interface::with_prefs(crate::prefs::Prefs::default());
        ui.opened(&session, 1.0);
        ui.colours.set_rgb(&session, 0xB17B62);
        session.fit_view();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("actual studio workspace canvas and interface"),
            size: wgpu::Extent3d { width: SIZE.0, height: SIZE.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let renderer = egui_wgpu::Renderer::new(&gpu.device, FORMAT, egui_wgpu::RendererOptions::default());
        Self { gpu, ctx, ui, input: Input::default(), session, renderer, target, time: 0. }
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.25;
        self.input.tick(&self.session);
        self.session.use_plugins(Arc::clone(&self.ui.prefs.plugins));
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SIZE.0 as f32, SIZE.1 as f32))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.clone().run_ui(raw, |ui| self.ui.show(ui, &self.session, &mut self.input));
        for (id, deltas) in std::mem::take(&mut output.textures_delta.set) {
            for delta in &deltas {
                crate::interface_pass::upload(&mut self.renderer, &self.gpu, id, delta);
            }
        }
        let free = std::mem::take(&mut output.textures_delta.free);
        let view = self.target.create_view(&Default::default());
        self.session.draw(&view, FORMAT, SIZE, procraft_engine::profile::Profile::Srgb, Instant::now());
        self.gpu.flush();
        let jobs = self.ctx.tessellate(output.shapes, 1.0);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [SIZE.0, SIZE.1], pixels_per_point: 1.0 };
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let uploads = crate::interface_pass::record(
            &mut self.renderer,
            &self.gpu,
            &mut encoder,
            &view,
            wgpu::LoadOp::Load,
            &jobs,
            &screen,
        )
        .expect("native canvas + interface rendering");
        self.gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
        for id in free {
            self.renderer.free_texture(&id);
        }
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.frame(Vec::new());
            std::thread::sleep(Duration::from_millis(85));
        }
    }
    fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    fn choose(&mut self, p: crate::workspace::Preset) {
        // Same one-shot request the native visible Commands/Workspace route
        // sends, followed by a real press on the actual rendered preset row.
        self.ui.workspace_requested = true;
        self.frame(Vec::new());
        self.frame(Vec::new());
        assert!(self.ui.workspaces.open);
        let key = crate::workspace::Selection::Builtin(p);
        let rect = self.ui.workspaces.preset_rects.iter().find(|(k, _)| *k == key).expect("actual picker row").1;
        self.click(rect.center());
        self.settle();
        assert_eq!(self.ui.workspaces.selected(), key);
        assert!(!self.ui.workspaces.open);
        assert!(crate::studio_skin::current(&self.ctx).is_some());
        assert!(crate::studio_skin::last_access(&self.ctx).is_some());
        self.session.fit_view();
        self.settle();
    }
    fn capture(&self, dir: &Path, name: &str) -> image::RgbaImage {
        let rgba =
            procraft_gpu::read_texture(&self.gpu, &self.target, SIZE.0, SIZE.1).expect("actual GPU RGBA readback");
        let image = image::RgbaImage::from_raw(SIZE.0, SIZE.1, rgba).unwrap();
        // Artwork is genuinely present; do not accept a blank interface.
        let chromatic = image
            .pixels()
            .filter(|p| {
                let [r, g, b, a] = p.0;
                a > 0 && r.max(g).max(b).saturating_sub(r.min(g).min(b)) > 25
            })
            .count();
        assert!(chromatic > 25000, "fixture artwork absent from native frame: {chromatic}");
        let path = dir.join(name);
        let mut file =
            std::fs::OpenOptions::new().write(true).create_new(true).open(&path).expect("fresh capture filename");
        image::DynamicImage::ImageRgba8(image.clone()).write_to(&mut file, image::ImageFormat::Png).unwrap();
        println!("native 1360×830 actual workspace {} · {} chromatic pixels", path.display(), chromatic);
        image
    }
}

#[test]
#[ignore = "explicit PROCRAFT_STUDIO_CAPTURE directory; actual GPU screenshots"]
fn native_workspace_actual_studio_focus_color_screenshots() {
    use crate::workspace::Preset;
    let Some(out) = std::env::var_os("PROCRAFT_STUDIO_CAPTURE").map(PathBuf::from) else {
        println!("no output directory requested");
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    let mut shot = Shot::new();
    shot.settle();
    let original = shot.session.copy_canvas().expect("actual native study artwork");
    let edits = shot.session.edits();
    shot.choose(Preset::Studio);
    assert!(shot.ui.floating.layout.shown(procraft_core::LayoutPiece::Layers).is_some());
    assert!(shot.ui.floating.layout.canvas_insets().right > 0.);
    let studio = shot.capture(&out, "procraft-studio-1360x830.png");
    shot.choose(Preset::CanvasFocus);
    assert!(!shot.ui.side_bar_shown);
    assert_eq!(shot.ui.floating.layout.canvas_insets(), procraft_core::LayoutInsets::default());
    let focus = shot.capture(&out, "procraft-canvas-focus-1360x830.png");
    shot.choose(Preset::Color);
    assert!(shot.ui.floating.layout.shown(procraft_core::LayoutPiece::Colours).is_some());
    let color = shot.capture(&out, "procraft-color-1360x830.png");
    assert_ne!(studio, focus);
    assert_ne!(focus, color);
    assert_eq!(shot.session.copy_canvas().expect("same study"), original);
    assert_eq!(shot.session.edits(), edits);
}
