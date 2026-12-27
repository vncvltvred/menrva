//! Optional actual desktop screenshot witness. Uses a fresh in-memory artwork
//! with an original synthetic landscape study, native workspace picker and
//! canvas + egui renderer. No real user file, profile or workspace store.
use std::path::{Path,PathBuf};
use std::sync::Arc;
use std::io::Write as _;
use std::hash::Hasher as _;
use std::process::{Child,Command,Stdio};
use std::sync::mpsc;
use std::time::{Duration,Instant};
use egui::{Event,Modifiers,PointerButton,Pos2,RawInput};
use menrva_gpu::wgpu;
use super::*;

const SIZE:(u32,u32)=(1360,830);
const ART:(u32,u32)=(960,640);
const FORMAT:wgpu::TextureFormat=wgpu::TextureFormat::Rgba8Unorm;
const VIDEO_FPS:u32=15;
const VIDEO_MAX_FRAMES:usize=450;
const VIDEO_MAX_BYTES:u64=64<<20;
const VIDEO_FRAME_BYTES:usize=SIZE.0 as usize*SIZE.1 as usize*4;

/// Proof-only, bounded one-frame-at-a-time pipe. Every input is a fresh
/// actual GPU readback of the app frame after real native UI input.
/// No recorded stills, image interpolation, or manufactured transitions.
struct NativeVideo{
    child:Option<Child>,
    send:Option<mpsc::SyncSender<Vec<u8>>>,
    ack:mpsc::Receiver<Result<(),String>>,
    pump:Option<std::thread::JoinHandle<()>>,
    path:PathBuf,
    probe:PathBuf,
    frames:usize,
    distinct:std::collections::HashSet<u64>,
}
impl NativeVideo{
    fn open(path:&Path)->Self{
        assert!(path.is_absolute()&&path.extension().is_some_and(|v|v=="mp4"));
        assert!(!path.exists(),"never overwrite another capture");
        let encoder=std::env::var_os("MENRVA_SHOWCASE_FFMPEG").map(PathBuf::from)
            .unwrap_or_else(||PathBuf::from("/usr/bin/ffmpeg"));
        let probe=std::env::var_os("MENRVA_SHOWCASE_FFPROBE").map(PathBuf::from)
            .unwrap_or_else(||encoder.with_file_name("ffprobe"));
        assert!(encoder.is_absolute()&&encoder.is_file()&&probe.is_absolute()&&probe.is_file(),"local FFmpeg/ffprobe required");
        let mut child=Command::new(encoder)
            .args(["-nostdin","-hide_banner","-loglevel","error","-n","-protocol_whitelist","file,pipe",
                "-f","rawvideo","-pix_fmt","rgba","-video_size","1360x830","-framerate","15","-i","pipe:0",
                "-map","0:v:0","-an","-sn","-dn","-c:v","libx264","-preset","fast","-crf","16",
                "-threads","2","-filter_threads","1","-pix_fmt","yuv420p","-movflags","+faststart",
                "-frames:v","450","-fs","67108864"])
            .arg(path).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::inherit())
            .spawn().expect("local silent video encoder");
        let mut stdin=child.stdin.take().expect("encoder input pipe");
        let (send,frames)=mpsc::sync_channel::<Vec<u8>>(1);
        let (received,ack)=mpsc::channel();
        let pump=std::thread::spawn(move||{
            for frame in frames{
                let result=stdin.write_all(&frame).map_err(|e|e.to_string());
                let ok=result.is_ok();
                if received.send(result).is_err()||!ok{break;}
            }
            // EOF finalizes the encoder, including its MP4 moov atom.
        });
        Self{child:Some(child),send:Some(send),ack,pump:Some(pump),path:path.to_path_buf(),probe,
            frames:0,distinct:std::collections::HashSet::new()}
    }
    fn push(&mut self,rgba:Vec<u8>){
        assert_eq!(rgba.len(),VIDEO_FRAME_BYTES,"actual full RGBA readback");
        assert!(self.frames<VIDEO_MAX_FRAMES,"native clip exceeded bounded duration");
        // A sanity witness for actual visual changes; this is not the
        // mechanism for comparing a particular feature's pixel receipts.
        let mut hash=std::collections::hash_map::DefaultHasher::new();hash.write(&rgba);
        self.distinct.insert(hash.finish());
        // We wait for each outstanding frame before the next one, so a
        // bounded queue cannot accumulate raw video or block indefinitely
        // behind a silent encoder. On a write timeout, Drop kills it.
        assert!(self.send.as_ref().unwrap().send(rgba).is_ok(),"encoder closed before its native frame");
        match self.ack.recv_timeout(Duration::from_secs(60)){
            Ok(Ok(()))=>self.frames+=1,
            Ok(Err(e))=>panic!("native video input failed: {e}"),
            Err(e)=>panic!("native video input timed out: {e}"),
        }
    }
    fn finish(mut self){
        // No outstanding writes: all pushed frames were acknowledged.
        drop(self.send.take());
        self.pump.take().unwrap().join().expect("native video pipe");
        let until=Instant::now()+Duration::from_secs(60);
        let status=loop{
            if let Some(status)=self.child.as_mut().unwrap().try_wait().expect("encoder status"){break status;}
            assert!(Instant::now()<until,"encoder did not finalize");
            std::thread::sleep(Duration::from_millis(100));
        };
        drop(self.child.take()); // already reaped
        assert!(status.success(),"FFmpeg refused native video");
        assert!(self.frames>=30&&self.distinct.len()>=8,"clip must show actual sequential changes");
        let bytes=std::fs::metadata(&self.path).expect("fresh MP4").len();
        assert!(bytes>0&&bytes<=VIDEO_MAX_BYTES+1024*1024,"unexpected encoded size {bytes}");
        // Independently count decoded video frames and verify the only
        // stream, dimensions, rate and codec. Size-capped/truncated
        // encodes cannot silently become deliverables.
        let output=Command::new(&self.probe).args(["-v","error","-count_frames","-show_entries",
            "stream=codec_type,codec_name,width,height,r_frame_rate,nb_read_frames,pix_fmt",
            "-of","default=noprint_wrappers=1"]).arg(&self.path).output().expect("local ffprobe");
        assert!(output.status.success(),"ffprobe refused native video");
        let text=String::from_utf8(output.stdout).unwrap();
        let lines:Vec<_>=text.lines().collect();
        let frame_line=format!("nb_read_frames={}",self.frames);
        for expected in ["codec_type=video","codec_name=h264","width=1360","height=830","r_frame_rate=15/1",
            "pix_fmt=yuv420p",frame_line.as_str()]{
            assert!(lines.contains(&expected),"native capture metadata missing {expected}: {text}");
        }
        assert_eq!(lines.iter().filter(|s|s.starts_with("codec_type=")).count(),1,"silent video only");
        println!("NATIVE LIVE FEATURE VIDEO {} · {} frames · 15 fps · {} distinct actual frames · {} bytes · no audio",
            self.path.display(),self.frames,self.distinct.len(),bytes);
    }
}
impl Drop for NativeVideo{
    fn drop(&mut self){
        drop(self.send.take());
        if let Some(mut child)=self.child.take(){
            let _=child.kill();let _=child.wait();
        }
        if let Some(pump)=self.pump.take(){let _=pump.join();}
    }
}

fn shade(a:[f32;3],b:[f32;3],t:f32,grain:f32)->image::Rgba<u8>{
    let rgb=std::array::from_fn::<u8,3,_>(|i|((a[i]+(b[i]-a[i])*t.clamp(0.,1.)+grain).clamp(0.,255.))as u8);
    let [r,g,b]=rgb;image::Rgba([r,g,b,255])
}
fn grain(x:u32,y:u32)->f32{
    let h=x.wrapping_mul(0x45d9f3b)^y.wrapping_mul(0x119de1f3);
    ((h^(h>>16))%100)as f32/100.*6.-3.
}
fn layer(session:&CanvasSession,name:&str,pixels:image::RgbaImage){
    let (width,height)=pixels.dimensions();
    let id=session.insert_image(menrva_core::ThumbnailImage{width,height,rgba:pixels.into_raw()},false).expect("actual native imported study layer");
    assert!(session.rename_layer(id,name.to_owned()));
}
fn study(session:&CanvasSession,folder:Option<PathBuf>){
    if let Some(folder)=folder {
        let manifest=std::fs::read_to_string(folder.join("layers.tsv")).expect("showcase layer manifest");
        let mut n=0;
        for line in manifest.lines().filter(|l|!l.trim().is_empty()){
            let (file,title)=line.split_once('\t').expect("filename and named layer");
            assert_eq!(Path::new(file).components().count(),1);
            assert!(file.ends_with(".png")&&!title.trim().is_empty());
            let rgba=image::open(folder.join(file)).expect("actual supplied procedural layer").into_rgba8();
            assert_eq!(rgba.dimensions(),ART);
            layer(session,title,rgba);n+=1;
        }
        assert!((4..=7).contains(&n),"art must have four to seven independent layers");
        return;
    }
    // Original bounded geometric dusk study for this test, not a supplied
    // painting or externally fetched asset. Each group is an actual layer.
    let sky=image::RgbaImage::from_fn(ART.0,ART.1,|x,y|{
        let (u,v)=(x as f32/ART.0 as f32,y as f32/ART.1 as f32);
        let n=grain(x,y);
        let disc=((u-0.69).powi(2)+(v-0.247).powi(2)*0.444).sqrt();
        if disc<0.059{shade([224.,166.,103.],[250.,212.,143.],v*1.2,n)}
        else{shade([46.,49.,67.],[205.,132.,100.],(v/0.64).clamp(0.,1.).sqrt(),n)}
    });
    layer(session,"Dusk · sky and light",sky);
    let forms=image::RgbaImage::from_fn(ART.0,ART.1,|x,y|{
        let (u,v)=(x as f32/ART.0 as f32,y as f32/ART.1 as f32);
        let n=grain(x,y);
        let far=0.43+0.08*(u*9.7+0.4).sin()+0.035*(u*28.).sin();
        let near=0.53+0.087*(u*6.8-0.6).cos()+0.033*(u*19.+1.).sin();
        if v>=near{shade([52.,57.,72.],[65.,62.,70.],(v-near)*8.,n)}
        else if v>=far{shade([114.,84.,94.],[135.,103.,102.],(v-far)*3.,n)}
        else{image::Rgba([0,0,0,0])}
    });
    layer(session,"Distant forms",forms);
    let water=image::RgbaImage::from_fn(ART.0,ART.1,|x,y|{
        let (u,v)=(x as f32/ART.0 as f32,y as f32/ART.1 as f32);
        let n=grain(x,y);
        let shore=0.61+0.025*(u*9.).sin();
        if v<shore{return image::Rgba([0,0,0,0]);}
        let bank=0.92-0.19*(1.-u).powi(2)+0.025*(u*22.).sin();
        if v>bank{return shade([32.,43.,50.],[50.,61.,59.],u,n);}
        let band=((v*125.).sin()*0.5+0.5).powi(5);
        let reflected=(1.-((u-0.69).abs()/(0.08+(v-shore)*0.49))).clamp(0.,1.)*band;
        let base=shade([58.,72.,80.],[39.,63.,69.],(v-shore)/0.39,n);
        let [r,g,b,_]=base.0;
        shade([f32::from(r),f32::from(g),f32::from(b)],[198.,134.,94.],reflected*0.78,n)
    });
    layer(session,"Water and foreground",water);
}
struct Shot{
    gpu:menrva_gpu::Gpu,ctx:egui::Context,ui:Interface,input:Input,
    session:Arc<CanvasSession>,renderer:egui_wgpu::Renderer,target:wgpu::Texture,time:f64,texts:Vec<(String,Pos2)>,
    fills:Vec<(Rect,egui::Color32)>,
    recording:Option<NativeVideo>,
}
impl Shot{
    fn new()->Self{Self::new_inner(ART,true)}
    fn blank_native(width:u32,height:u32)->Self{Self::new_inner((width,height),false)}
    fn abstract_native()->Self{
        let folder=PathBuf::from(std::env::var_os("MENRVA_SHOWCASE_ABSTRACT_ART")
            .expect("explicit abstract study layer manifest"));
        Self::new_with_folder(ART,true,Some(folder))
    }
    fn new_inner(art:(u32,u32),with_study:bool)->Self{
        Self::new_with_folder(art,with_study,std::env::var_os("MENRVA_SHOWCASE_ART").map(PathBuf::from))
    }
    fn new_with_folder(art:(u32,u32),with_study:bool,folder:Option<PathBuf>)->Self{
        let gpu=menrva_gpu::Gpu::headless().expect("actual headless renderer for workspace screenshot/video");
        let session=CanvasSession::new(art.0,art.1);
        session.set_display_scale(1.0);session.use_gpu(gpu.clone());session.show_in(SIZE.0,SIZE.1);
        if with_study{study(&session,folder);}
        let ctx=egui::Context::default();crate::look::install_fonts_now(&ctx);
        // with_prefs uses a fresh in-memory workspace store, unlike the app's
        // disk-loading constructor. The test never imports real user prefs.
        let mut ui=Interface::with_prefs(crate::prefs::Prefs::default());
        ui.opened(&session,1.0);ui.colours.set_rgb(&session,0xCEAA6B);
        session.fit_view();
        let target=gpu.device.create_texture(&wgpu::TextureDescriptor{
            label:Some("actual studio workspace canvas and interface"),
            size:wgpu::Extent3d{width:SIZE.0,height:SIZE.1,depth_or_array_layers:1},
            mip_level_count:1,sample_count:1,dimension:wgpu::TextureDimension::D2,format:FORMAT,
            usage:wgpu::TextureUsages::RENDER_ATTACHMENT|wgpu::TextureUsages::COPY_SRC,view_formats:&[],
        });
        let renderer=egui_wgpu::Renderer::new(&gpu.device,FORMAT,egui_wgpu::RendererOptions::default());
        Self{gpu,ctx,ui,input:Input::default(),session,renderer,target,time:0.,texts:Vec::new(),fills:Vec::new(),recording:None}
    }
    fn start_recording(&mut self,path:&Path){
        assert!(self.recording.is_none());
        self.recording=Some(NativeVideo::open(path));
    }
    fn finish_recording(&mut self){
        assert_eq!(self.gpu.errors(),0,"native GPU must have rendered successfully");
        self.recording.take().expect("native active capture").finish();
    }
    fn hold_frames(&mut self,count:usize){
        assert!(count<=VIDEO_MAX_FRAMES);
        for _ in 0..count{self.frame(Vec::new());}
    }
    fn frame(&mut self,events:Vec<Event>){
        self.time+=if self.recording.is_some(){1./f64::from(VIDEO_FPS)}else{0.25};
        self.input.tick(&self.session);
        self.session.use_plugins(Arc::clone(&self.ui.prefs.plugins));
        let raw=RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(SIZE.0 as f32,SIZE.1 as f32))),
            time:Some(self.time),events,..Default::default()};
        let mut output=self.ctx.clone().run_ui(raw,|ui|self.ui.show(ui,&self.session,&mut self.input));
        for (id,deltas) in std::mem::take(&mut output.textures_delta.set){
            for delta in &deltas{crate::interface_pass::upload(&mut self.renderer,&self.gpu,id,delta);}
        }
        let free=std::mem::take(&mut output.textures_delta.free);
        let view=self.target.create_view(&Default::default());
        self.session.draw(&view,FORMAT,SIZE,menrva_engine::profile::Profile::Srgb,Instant::now());
        self.gpu.flush();
        fn labels(s:&egui::Shape,clip:Rect,out:&mut Vec<(String,Pos2)>,fills:&mut Vec<(Rect,egui::Color32)>){
            match s{
                egui::Shape::Text(t)=>{let p=t.pos+t.galley.size()/2.0;if clip.contains(p){out.push((t.galley.text().to_owned(),p));}},
                egui::Shape::Rect(r)=>{if clip.contains(r.rect.min)&&clip.contains(r.rect.max)&&r.rect.is_positive(){
                    fills.push((r.rect,r.fill));
                }},
                egui::Shape::Vec(a)=>for s in a{labels(s,clip,out,fills)},
                _=>{}
            }
        }
        self.texts.clear();self.fills.clear();
        for s in &output.shapes{labels(&s.shape,s.clip_rect,&mut self.texts,&mut self.fills);}
        let jobs=self.ctx.tessellate(output.shapes,1.0);
        let screen=egui_wgpu::ScreenDescriptor{size_in_pixels:[SIZE.0,SIZE.1],pixels_per_point:1.0};
        let mut encoder=self.gpu.device.create_command_encoder(&Default::default());
        let uploads=crate::interface_pass::record(&mut self.renderer,&self.gpu,&mut encoder,&view,
            wgpu::LoadOp::Load,&jobs,&screen).expect("native canvas + interface rendering");
        self.gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
        for id in free{self.renderer.free_texture(&id);}
        if let Some(recording)=self.recording.as_mut(){
            let rgba=menrva_gpu::read_texture(&self.gpu,&self.target,SIZE.0,SIZE.1)
                .expect("actual submitted native video frame");
            recording.push(rgba);
        }
    }
    fn settle(&mut self){for _ in 0..6{self.frame(Vec::new());std::thread::sleep(Duration::from_millis(85));}}
    fn click(&mut self,at:Pos2){
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true,false]{
            self.frame(vec![Event::PointerButton{pos:at,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE}]);
        }
    }
    /// Actual pointer drag for native egui controls (not injected canvas pixels).
    fn drag(&mut self,from:Pos2,to:Pos2,steps:usize){
        assert!((1..=60).contains(&steps));
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![Event::PointerButton{pos:from,button:PointerButton::Primary,pressed:true,modifiers:Modifiers::NONE}]);
        for i in 1..=steps{self.frame(vec![Event::PointerMoved(from+(to-from)*(i as f32/steps as f32))]);}
        self.frame(vec![Event::PointerButton{pos:to,button:PointerButton::Primary,pressed:false,modifiers:Modifiers::NONE}]);
    }
    fn key(&mut self,key:egui::Key,modifiers:Modifiers){
        for pressed in [true,false]{
            self.frame(vec![Event::Key{key,physical_key:Some(key),pressed,repeat:false,modifiers}]);
        }
    }
    fn label_pos(&self,words:&str)->Pos2{
        self.texts.iter().find(|(s,_)|s==words).unwrap_or_else(||panic!("missing native UI label {words}")).1
    }
    fn region_bytes(&self,rect:Rect)->Vec<u8>{
        let screen=Rect::from_min_size(Pos2::ZERO,vec2(SIZE.0 as f32,SIZE.1 as f32));
        assert!(rect.is_positive()&&screen.contains(rect.min)&&screen.contains(rect.max));
        let (x0,x1,y0,y1)=(rect.left().ceil() as usize,rect.right().floor() as usize,
            rect.top().ceil() as usize,rect.bottom().floor() as usize);
        assert!(x1>x0&&y1>y0);
        let raw=menrva_gpu::read_texture(&self.gpu,&self.target,SIZE.0,SIZE.1).expect("actual feature region");
        assert_eq!(raw.len(),VIDEO_FRAME_BYTES);
        let mut crop=Vec::with_capacity((x1-x0)*(y1-y0)*4);
        for y in y0..y1{
            crop.extend_from_slice(&raw[(y*SIZE.0 as usize+x0)*4..(y*SIZE.0 as usize+x1)*4]);
        }
        crop
    }
    /// Same real visible Workspace actions as the app's native journeys,
    /// never a test-side workspace request while capturing video.
    fn choose_visible(&mut self,p:crate::workspace::Preset){
        use crate::look::pc;
        if let Some([_,desk])=crate::studio_skin::last_access(&self.ctx){
            self.click(desk.center());self.settle();
        }else{
            // Legacy's real top-bar Actions route, at the native bar geometry.
            let (_,gap)=pc::bar_gaps(SIZE.0 as f32);
            self.click(egui::pos2(pc::BAR_MARGIN+pc::GALLERY_WIDTH+gap+pc::BAR_BUTTON_WIDTH/2.,pc::BAR_HEIGHT/2.));
            self.settle();
            assert_eq!(self.ui.open,Some(Popover::Actions));
            if !self.has_label(menrva_core::tr("Workspaces")){self.tap_label(menrva_core::tr("Canvas"));}
            self.tap_label(menrva_core::tr("Workspaces"));
        }
        assert!(self.ui.workspaces.open,"actual native workspace chooser");
        let key=crate::workspace::Selection::Builtin(p);
        let rect=self.ui.workspaces.preset_rects.iter().find(|(k,_)|*k==key)
            .expect("actual visible workspace row").1;
        assert!(rect.is_positive()&&Rect::from_min_size(Pos2::ZERO,vec2(SIZE.0 as f32,SIZE.1 as f32)).contains(rect.center()));
        self.click(rect.center());self.settle();
        assert_eq!(self.ui.workspaces.selected(),key);
        assert!(!self.ui.workspaces.open);
        assert!(crate::studio_skin::current(&self.ctx).is_some());
        // Preserve the ordinary app's resulting document/view; do not
        // switch away to another screenshot fixture or programmatically fit.
    }
    fn choose(&mut self,p:crate::workspace::Preset){
        // Same one-shot request the native visible Commands/Workspace route
        // sends, followed by a real press on the actual rendered preset row.
        self.ui.workspace_requested=true;self.frame(Vec::new());self.frame(Vec::new());
        assert!(self.ui.workspaces.open);
        let key=crate::workspace::Selection::Builtin(p);
        let rect=self.ui.workspaces.preset_rects.iter().find(|(k,_)|*k==key).expect("actual picker row").1;
        self.click(rect.center()); self.settle();
        assert_eq!(self.ui.workspaces.selected(),key);
        assert!(!self.ui.workspaces.open);
        assert!(crate::studio_skin::current(&self.ctx).is_some());
        assert!(crate::studio_skin::last_access(&self.ctx).is_some());
        self.session.fit_view();self.settle();
    }
    fn tap_label(&mut self,words:&str){
        let p=self.label_pos(words);
        self.click(p);self.settle();
    }
    fn has_label(&self,words:&str)->bool{self.texts.iter().any(|(s,_)|s==words)}
    fn capture(&self,dir:&Path,name:&str)->image::RgbaImage{
        let rgba=menrva_gpu::read_texture(&self.gpu,&self.target,SIZE.0,SIZE.1).expect("actual GPU RGBA readback");
        let image=image::RgbaImage::from_raw(SIZE.0,SIZE.1,rgba).unwrap();
        // Artwork is genuinely present; do not accept a blank interface.
        let chromatic=image.pixels().filter(|p|{
            let [r,g,b,a]=p.0;a>0&&r.max(g).max(b).saturating_sub(r.min(g).min(b))>25
        }).count();
        if name.starts_with("08-")||name.starts_with("09-")||name.starts_with("10-")||name.starts_with("abstract-munsell-"){
            assert!(!self.texts.is_empty(),"study renderer has no actual UI labels");
            assert!(image.pixels().any(|p|p.0[0]>140),"empty study frame");
        }else{assert!(chromatic>25000,"fixture artwork absent from native frame: {chromatic}");}
        let path=dir.join(name);
        let mut file=std::fs::OpenOptions::new().write(true).create_new(true).open(&path).expect("fresh capture filename");
        image::DynamicImage::ImageRgba8(image.clone()).write_to(&mut file,image::ImageFormat::Png).unwrap();
        println!("native 1360×830 actual workspace {} · {} chromatic pixels",path.display(),chromatic);
        image
    }
}

#[test]
#[ignore="explicit PROCRAFT_STUDIO_CAPTURE directory; actual GPU screenshots"]
fn native_workspace_actual_studio_focus_color_screenshots(){
    use crate::workspace::Preset;
    let Some(out)=std::env::var_os("PROCRAFT_STUDIO_CAPTURE").map(PathBuf::from)else{
        println!("no output directory requested");return;
    };
    std::fs::create_dir_all(&out).unwrap();
    let mut shot=Shot::new();shot.settle();
    let original=shot.session.copy_canvas().expect("actual native study artwork");
    let edits=shot.session.edits();
    shot.choose(Preset::Studio);
    assert!(shot.ui.floating.layout.shown(menrva_core::LayoutPiece::Layers).is_some());
    assert!(shot.ui.floating.layout.canvas_insets().right>0.);
    let studio=shot.capture(&out,"procraft-studio-1360x830.png");
    shot.choose(Preset::CanvasFocus);
    assert!(!shot.ui.side_bar_shown);
    assert_eq!(shot.ui.floating.layout.canvas_insets(),menrva_core::LayoutInsets::default());
    let focus=shot.capture(&out,"procraft-canvas-focus-1360x830.png");
    shot.choose(Preset::Color);
    assert!(shot.ui.floating.layout.shown(menrva_core::LayoutPiece::Colours).is_some());
    let color=shot.capture(&out,"procraft-color-1360x830.png");
    assert_ne!(studio,focus);assert_ne!(focus,color);
    assert_eq!(shot.session.copy_canvas().expect("same study"),original);
    assert_eq!(shot.session.edits(),edits);
}


#[test]
#[ignore="explicit procedural layer workspace + actual native desktop readback; never tablet"]
fn menrva_readme_native_showcase(){
    use crate::workspace::Preset;
    let out=PathBuf::from(std::env::var_os("MENRVA_SHOWCASE_CAPTURE").expect("fresh screenshot directory"));
    assert!(std::env::var_os("MENRVA_SHOWCASE_ART").is_some());
    std::fs::create_dir_all(&out).unwrap();
    let mut shot=Shot::new();shot.settle();
    let original=shot.session.copy_canvas().expect("actual native imported artwork");
    let edits=shot.session.edits();
    shot.choose(Preset::Studio);
    shot.capture(&out,"01-studio.png");
    shot.choose(Preset::CanvasFocus);
    shot.capture(&out,"02-canvas-focus.png");
    shot.choose(Preset::BrushMaterial);
    shot.capture(&out,"03-brush-library.png");
    shot.choose(Preset::LayersComposite);
    shot.capture(&out,"04-layers-and-adjustments.png");
    shot.choose(Preset::Color);
    shot.capture(&out,"05-colour-studio.png");
    shot.ui.colours.mode=crate::colours::Mode::Munsell;shot.settle();
    assert!(shot.has_label(menrva_core::tr("Solid")));
    shot.capture(&out,"06-munsell-atlas.png");
    shot.tap_label(menrva_core::tr("Solid"));
    shot.capture(&out,"07-munsell-solid.png");
    assert_eq!(shot.session.copy_canvas().unwrap(),original);
    assert_eq!(shot.session.edits(),edits);
    drop(shot);
    // Fresh interface + artwork for independent studies, never alter previous image.
    let mut science=Shot::new();science.settle();
    let science_original=science.session.copy_canvas().unwrap();
    let science_edits=science.session.edits();
    science.ui.scientific_atelier=Some(Default::default());
    for _ in 0..40{
        science.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(150));
        if science.texts.iter().any(|(s,_)|s.contains("960×640")){break;}
    }
    assert!(science.has_label(menrva_core::tr("Scientific Atelier")));
    assert!(science.texts.iter().any(|(s,_)|s.contains("960×640")),"native bounded artwork capture never completed");
    science.capture(&out,"08-scientific-scale.png");
    science.tap_label(menrva_core::tr("Values"));
    science.capture(&out,"09-value-study.png");
    science.tap_label(menrva_core::tr("Edges"));
    science.capture(&out,"10-edge-study.png");
    assert_eq!(science.session.copy_canvas().unwrap(),science_original);
    assert_eq!(science.session.edits(),science_edits);
    println!("actual Menrva desktop GPU fixture: 10 rendered screenshots; all artwork bytes and edit counts unchanged");
}

fn live_video_out()->PathBuf{
    let out=PathBuf::from(std::env::var_os("MENRVA_SHOWCASE_VIDEO").expect("fresh native video directory"));
    assert!(out.is_absolute());
    std::fs::create_dir_all(&out).unwrap();
    out
}

#[test]
#[ignore="explicit MENRVA_SHOWCASE_VIDEO, actual layered native desktop interaction and GPU video"]
fn menrva_readme_live_workspace_layer_brush(){
    use crate::workspace::Preset;
    let out=live_video_out();
    assert!(std::env::var_os("MENRVA_SHOWCASE_ART").is_some());
    let mut shot=Shot::new();shot.settle();
    // Initial composition setup only. All feature actions below are real
    // visible native interactions on this one continuously rendered study.
    shot.choose_visible(Preset::Studio);shot.session.fit_view();shot.settle();
    let original=shot.session.copy_canvas().expect("actual starting layered artwork");
    let original_layers=shot.session.layers();
    let before_edits=shot.session.edits();
    let original_color=shot.session.color();let original_profile=shot.session.profile();
    let seam=original_layers.iter().find(|l|l.name=="Broken gilt seam"&&l.visible)
        .expect("actual supplied gilt seam layer identity").id;
    let row_box=|s:&Shot|{
        let row=s.ui.layers.row_look(seam).1.expect("actual visible layer row rectangle");
        // layers.rs ordinary row visibility box center is right-8-44/2.
        let at=egui::pos2(row.right()-30.,row.center().y);
        assert!(row.contains(at));at
    };
    shot.start_recording(&out.join("workspace-layer-brush.mp4"));
    shot.hold_frames(15);
    shot.click(row_box(&shot));shot.settle();
    assert!(!shot.session.layers().iter().find(|l|l.id==seam).unwrap().visible);
    assert_ne!(shot.session.copy_canvas().unwrap(),original,"hiding the gilt seam changes the actual composite");
    shot.hold_frames(20);
    shot.click(row_box(&shot));shot.settle();
    assert!(shot.session.layers().iter().find(|l|l.id==seam).unwrap().visible);
    assert_eq!(shot.session.copy_canvas().unwrap(),original,"restored layer has the original composite");
    assert_eq!(shot.session.layers(),original_layers);
    assert!(shot.session.edits()>before_edits,"actual visibility edit history");
    shot.hold_frames(15);

    shot.choose_visible(Preset::BrushMaterial);
    assert!(shot.ui.floating.layout.shown(menrva_core::LayoutPiece::Brushes).is_some());
    shot.hold_frames(10);
    let pens=shot.session.brush_library().into_iter().find(|s|s.name==menrva_core::tr("Pens"))
        .expect("actual bundled Pens brush set");
    shot.tap_label(&pens.name);
    let after_set=shot.session.current_brush();
    // Select a genuinely visible real row with stable brush identity,
    // not a guessed name, private model setter, or fake cursor highlight.
    let choice=pens.brushes.iter().find(|b|b.id!=after_set.id&&shot.has_label(&b.name))
        .expect("actual visible different brush").clone();
    shot.tap_label(&choice.name);
    assert_eq!(shot.session.current_brush().id,choice.id,"actual brush selection");
    shot.hold_frames(22);

    shot.choose_visible(Preset::LayersComposite);
    assert!(shot.ui.floating.layout.shown(menrva_core::LayoutPiece::Layers).is_some());
    assert!(shot.ui.floating.layout.shown(menrva_core::LayoutPiece::Adjustments).is_some());
    shot.hold_frames(17);
    shot.choose_visible(Preset::CanvasFocus);
    assert!(!shot.ui.side_bar_shown);
    assert_eq!(shot.ui.floating.layout.canvas_insets(),menrva_core::LayoutInsets::default());
    shot.hold_frames(20);
    assert_eq!(shot.session.copy_canvas().unwrap(),original);
    assert_eq!(shot.session.layers(),original_layers);
    assert_eq!(shot.session.color(),original_color);assert_eq!(shot.session.profile(),original_profile);
    assert_eq!(shot.session.current_brush().id,choice.id);
    shot.finish_recording();
    println!("native workspace video receipts: actual named layer concealed/restored, brush id {} selected, native desks navigated, original artwork restored",choice.id);
}

/// A visible atlas cell is identified by its actual painted square and
/// exact in-gamut RGB on the current admitted hue leaf. Footer notation
/// and real color commit are checked after clicking, not inferred from
/// a synthetic lattice or an assumed position.
fn live_atlas_cell(shot:&Shot,hue:u8,current:u32)->(usize,Pos2){
    use menrva_core::munsell::chips;
    let top=shot.label_pos(menrva_core::tr("Study")).y+20.;
    let bottom=shot.texts.iter().find(|(s,_)|
        s==menrva_core::tr("Use color")||s==menrva_core::tr("Use clipped approx."))
        .expect("actual atlas footer").1.y-48.;
    let candidates=shot.fills.iter().filter(|(r,c)|{
        (r.width()-24.).abs()<1.0&&(r.height()-24.).abs()<1.0&&c.a()==255
            &&r.center().y>top&&r.center().y<bottom&&r.center().x>SIZE.0 as f32-390.
    }).filter_map(|(r,c)|{
        let rgb=(u32::from(c.r())<<16)|(u32::from(c.g())<<8)|u32::from(c.b());
        if rgb==current{return None;}
        let mut matches=chips().iter().enumerate().filter(|(_,chip)|
            chip.hue==Some(hue)&&chip.in_gamut&&chip.rgb==rgb);
        let (index,chip)=matches.next()?;
        if matches.next().is_some(){return None;}
        Some(((chip.value_tenths.abs_diff(50),chip.chroma.abs_diff(6)),index,r.center()))
    });
    let (_,index,at)=candidates.min_by_key(|(preference,_,_)|*preference)
        .expect("real visible in-gamut hue cell, unique exact RGB");
    (index,at)
}
fn live_solid_plot(shot:&Shot)->Rect{
    let top=shot.label_pos(menrva_core::tr("All")).y+8.;
    let bottom=shot.texts.iter().filter(|(s,_)|s.contains("C0–")||s.contains("fixed V"))
        .map(|(_,p)|p.y).min_by(|a,b|a.total_cmp(b)).expect("actual solid axis caption");
    // Actual plot background is the only large filled rectangle between
    // the control row and the rendered axis caption. Use the rendered
    // geometry rather than guessing a UI theme color or pointer bounds.
    shot.fills.iter().filter(|(r,_)|r.left()>SIZE.0 as f32-450.
        &&r.top()>top&&r.bottom()<bottom+1.&&r.width()>200.&&r.height()>100.)
        .max_by(|(a,_),(b,_)|a.area().total_cmp(&b.area())).map(|(r,_)|*r)
        .expect("actual painted Munsell plot bounding rectangle")
}
fn live_changed_pixels(before:&[u8],after:&[u8])->usize{
    assert_eq!(before.len(),after.len());
    before.chunks_exact(4).zip(after.chunks_exact(4)).filter(|(a,b)|a!=b).count()
}

#[test]
#[ignore="explicit MENRVA_SHOWCASE_VIDEO, actual Atlas/Solid/Study controls and GPU video"]
fn menrva_readme_live_munsell_atlas_solid_study(){
    use crate::workspace::Preset;
    use crate::look::pc;
    use menrva_core::{tr,munsell::{chips,hue_label,lookup_notation,notation}};
    let out=live_video_out();
    let stills=out.join("abstract-munsell-stills");
    std::fs::create_dir(&stills).expect("fresh actual abstract study PNG directory");
    let mut shot=Shot::abstract_native();shot.settle();
    shot.choose_visible(Preset::CanvasFocus);shot.session.fit_view();shot.settle();
    let original=shot.session.copy_canvas().unwrap();let edits=shot.session.edits();
    assert!(!original.rgba.is_empty()&&original.rgba.chunks_exact(4).any(|p|p[3]!=0&&p!=&original.rgba[..4]),
        "actual nonuniform imported abstract artwork");
    let source_color=shot.session.color();let source_rgb=crate::colours::to_hex(shot.ui.colours.rgb());
    shot.start_recording(&out.join("munsell-atlas-solid-study.mp4"));
    shot.hold_frames(10);
    // The actual native color button opens the docked 376-point panel;
    // it is more legible than the compact floating color viewport.
    let button=egui::pos2(SIZE.0 as f32-pc::BAR_MARGIN-pc::BAR_BUTTON_WIDTH/2.,pc::BAR_HEIGHT/2.);
    shot.click(button);shot.settle();
    assert_eq!(shot.ui.open,Some(Popover::Colour));
    shot.tap_label(tr("Munsell"));
    assert_eq!(shot.ui.colours.mode,crate::colours::Mode::Munsell);
    assert!(shot.has_label(tr("Solid"))&&shot.has_label(tr("Study")));
    shot.tap_label("BG");shot.tap_label(hue_label(21));
    let (staged,at)=live_atlas_cell(&shot,21,source_rgb);
    shot.click(at);shot.settle();
    assert!(shot.has_label(&notation(&chips()[staged])),"actual staged atlas notation");
    assert_eq!(shot.session.color(),source_color,"atlas staging does not commit");
    shot.hold_frames(22);
    shot.capture(&stills,"abstract-munsell-atlas.png");

    shot.tap_label(tr("Solid"));
    let plot=live_solid_plot(&shot);
    let inner=plot.shrink(12.);
    let before=shot.region_bytes(inner);
    let center=plot.center();
    let motion=vec2(plot.width()*0.30,-plot.height()*0.14);
    assert!(plot.contains(center+motion));
    shot.drag(center,center+motion,15);
    shot.frame(vec![Event::PointerMoved(egui::pos2(800.,80.))]);shot.settle();
    let after=shot.region_bytes(inner);
    assert!(live_changed_pixels(&before,&after)>500,"native drag must really rotate the discrete tree");
    assert_eq!(shot.session.color(),source_color);
    shot.hold_frames(15);
    shot.capture(&stills,"abstract-munsell-solid.png");
    shot.tap_label(tr("Outside"));
    let outside=shot.region_bytes(inner);
    assert!(live_changed_pixels(&after,&outside)>500,"actual gamut filter visibly changes the tree");
    shot.hold_frames(10);
    shot.tap_label(tr("All"));
    shot.tap_label(tr("Slice"));
    let caption=shot.texts.iter().find(|(s,_)|s.contains("fixed V")).expect("actual fixed-V slice caption").0.clone();
    shot.tap_label("V+");
    let next=shot.texts.iter().find(|(s,_)|s.contains("fixed V")).expect("changed fixed-V slice caption").0.clone();
    assert_ne!(caption,next,"actual discrete value slice changed");
    shot.hold_frames(15);
    shot.tap_label(tr("Section"));
    let section=shot.texts.iter().find(|(s,_)|s.contains(" / ")&&s.contains("C0–")).expect("actual opposing hue section").0.clone();
    shot.tap_label("H+");
    let shifted=shot.texts.iter().find(|(s,_)|s.contains(" / ")&&s.contains("C0–")).expect("actual changed meridian").0.clone();
    assert_ne!(section,shifted);
    shot.hold_frames(14);
    assert_eq!(shot.session.color(),source_color);

    shot.tap_label(tr("Study"));
    assert!(shot.has_label(tr("Compare"))&&shot.has_label(tr("Find")));
    shot.tap_label("N 2/");
    let plate=shot.fills.iter().find(|(r,_)|(r.height()-68.).abs()<1.0&&r.width()>200.
        &&r.left()>SIZE.0 as f32-450.).expect("actual native comparison plate").0.shrink(3.);
    let dark=shot.region_bytes(plate);
    shot.hold_frames(12);
    shot.tap_label("N 8/");
    let light=shot.region_bytes(plate);
    assert!(live_changed_pixels(&dark,&light)>500,"actual neutral backing changes displayed context");
    assert_eq!(shot.session.color(),source_color);
    shot.hold_frames(12);
    shot.capture(&stills,"abstract-munsell-study.png");
    shot.tap_label(tr("Chroma"));
    assert!(shot.has_label(tr("Same hue and value · increasing chroma")),"actual chroma reference study");
    shot.hold_frames(15);

    // Exact source notation in the real text field; type actual key
    // events, then use the visible Find and explicit Use color controls.
    shot.tap_label(tr("Compare"));
    let find=shot.label_pos(tr("Find"));
    shot.click(egui::pos2(find.x-70.,find.y));
    shot.key(egui::Key::A,Modifiers{ctrl:true,command:true,..Modifiers::NONE});
    let note="5R 4/6";
    for ch in note.chars(){shot.frame(vec![Event::Text(ch.to_string())]);}
    shot.tap_label(tr("Find"));
    let expected=lookup_notation(note).expect("real exact source notation");
    let chip=&chips()[expected];assert!(chip.in_gamut);
    let hex=format!("#{:06X}",chip.rgb);
    assert!(shot.texts.iter().any(|(s,_)|s.starts_with(&hex)),"actual exact candidate display receipt");
    assert_eq!(shot.session.color(),source_color,"lookup stays staged");
    shot.hold_frames(18);
    shot.tap_label(tr("Use color"));
    assert_eq!(crate::colours::to_hex(shot.ui.colours.rgb()),chip.rgb);
    let actual:[f32;3]=shot.session.color().try_into().unwrap();
    assert_eq!(crate::colours::to_hex(actual),chip.rgb,"explicit native Use color commits real brush RGB");
    shot.hold_frames(24);
    assert_eq!(shot.session.copy_canvas().unwrap(),original);
    assert_eq!(shot.session.edits(),edits);
    shot.finish_recording();
    println!("native Munsell video receipts: actual staged sample, tree rotation/filter, value/meridian controls, backing comparison, exact notation committed only by Use color; artwork unchanged");
}
// Oil relief, finite Wet Material, and scientific studies: actual native video
// journeys. Append once to the shared proof-only studio_capture.rs after the
// common recorder/blank_native/choose_visible helpers. No application edits.
impl Shot {
    fn demo_open_atelier(&mut self) {
        // Click the native header's real Commands cell, type the actual
        // command query, and click the rendered result. Never set Atelier state.
        let [commands,_]=crate::studio_skin::last_access(&self.ctx).expect("native studio header Commands");
        self.click(commands.center());
        self.settle();
        assert!(self.ui.command_palette.is_some(),"visible Commands route");
        self.frame(vec![Event::Text("Scientific Atelier".to_owned())]);
        self.hold_frames(5);
        self.tap_label("Scientific Atelier  ·  Scientific color");
        assert!(self.ui.command_palette.is_none());
        assert!(self.ui.scientific_atelier.is_some());
        assert!(self.has_label(menrva_core::tr("Scientific Atelier")));
    }

    fn demo_brush_plus(&mut self) {
        let window=self.ui.floating.layout.shown(menrva_core::LayoutPiece::Brushes)
            .expect("visible Brush & material workspace brush library");
        assert!(!window.folded);
        // Exact production Library::show body and plus geometry, transformed
        // from the floating panel's own points to actual window coordinates.
        let (rect,space)=crate::floating_panels::Floating::space(&self.ctx,window);
        let body=crate::panel::body(crate::panel::floating_rect(rect));
        let center=Pos2::new(body.right()-12.-41.+20.5,body.top()+12.+20.);
        self.click(space.to_window*center);
        self.settle(); // actual 0.3 s menu animation, not the test bypass
        assert!(self.has_label(menrva_core::tr("Live Oil / Body")),"actual Brushes + menu");
        self.hold_frames(8);
    }

    fn demo_scroll_until_label(&mut self, label:&str) {
        let wanted=menrva_core::tr(label);
        if self.has_label(wanted){return;}
        // The normal Atelier inner vertical ScrollArea. Pointer is inside its
        // content and away from fixed header tabs. Bounded in both directions
        // in case the retained per-tab scroll state was already low.
        self.frame(vec![Event::PointerMoved(Pos2::new(700.,480.))]);
        for dy in [-330.,300.] {
            for _ in 0..8{
                self.frame(vec![Event::MouseWheel {
                    unit:egui::MouseWheelUnit::Point,delta:vec2(0.,dy),
                    phase:egui::TouchPhase::Move,source:egui::MouseWheelSource::Wheel,
                    modifiers:Modifiers::NONE,
                }]);
                self.hold_frames(4);
                if self.has_label(wanted){return;}
            }
        }
        panic!("actual Atelier control never scrolled into view: {label}");
    }

    fn demo_wait_for_label(&mut self, label:&str) {
        let wanted=menrva_core::tr(label);
        for _ in 0..48 {
            if self.has_label(wanted){return;}
            self.frame(Vec::new());
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("actual native study never completed: {label}");
    }

    fn demo_paper_rect(&self)->Rect{
        let info=self.session.info();
        let m=self.session.view_matrix();
        assert_eq!(m.len(),6);
        let at=|x:f32,y:f32|Pos2::new(m[0]*x+m[2]*y+m[4],m[1]*x+m[3]*y+m[5]);
        let (w,h)=(info.width as f32,info.height as f32);
        Rect::from_points(&[at(0.,0.),at(w,0.),at(0.,h),at(w,h)])
            .intersect(Rect::from_min_size(Pos2::ZERO,vec2(SIZE.0 as f32,SIZE.1 as f32))).shrink(2.)
    }

    fn demo_current_painted(&self)->usize{
        let id=self.session.layers().into_iter().find(|l|l.current).expect("native selected scratch layer").id;
        self.session.copy_layer_contents(id).map_or(0,|p|
            p.rgba.chunks_exact(4).filter(|px|px[3]>0).count())
    }

    /// Original synthetic pressure samples sent through the actual native
    /// CanvasSession stroke owner. They are deliberately not claimed as tablet
    /// input. All recorded pixels come from Shot::frame's real native renderer.
    fn demo_material_stroke(&mut self, from:(f32,f32), to:(f32,f32),
                            pressure:(f32,f32), wiggle:f32, lean:f32) {
        use menrva_core::{PenSample,PointerKind};
        assert!(self.ui.scientific_atelier.is_none()&&self.ui.command_palette.is_none(),
            "painting only on the visible canvas, never under a modal");
        let m=self.session.view_matrix();
        assert_eq!(m.len(),6);
        let now=self.time*1000.;
        let point=|k:usize| {
            let t=k as f32/16.;
            let (x,y)=(from.0+(to.0-from.0)*t,
                from.1+(to.1-from.1)*t+wiggle*(std::f32::consts::TAU*t).sin());
            let (sx,sy)=(m[0]*x+m[2]*y+m[4],m[1]*x+m[3]*y+m[5]);
            PenSample {x:sx,y:sy,pressure:pressure.0+(pressure.1-pressure.0)*t,
                tilt:lean,orientation:0.5+1.2*t,time_ms:now+k as f64*8.,roll:0.}
        };
        let paper=self.demo_paper_rect();
        assert!((0..=16).all(|k|{let p=point(k);paper.contains(Pos2::new(p.x,p.y))}));
        let before=self.session.edits();
        self.session.stroke_begin(PointerKind::Stylus,vec![point(0)]);
        self.frame(Vec::new());
        for k in 1..=16{
            self.session.stroke_add(vec![point(k)]);
            self.frame(Vec::new());
        }
        self.session.stroke_end(Vec::new());
        self.settle();
        assert!(self.session.edits()>before,"actual native stroke did not commit");
        assert!(self.demo_current_painted()>0,"actual native layer has no settled paint");
        self.hold_frames(10);
    }

    fn demo_abstract_native(folder:&Path)->Self{
        // A separate original abstract-layer fixture, never mutate the process
        // environment to make the generic landscape loader use a different source.
        let mut shot=Self::blank_native(ART.0,ART.1);
        let manifest=std::fs::read_to_string(folder.join("layers.tsv")).expect("abstract layer manifest");
        let mut count=0;
        for line in manifest.lines().filter(|l|!l.trim().is_empty()){
            let (file,title)=line.split_once('\t').expect("filename and named layer");
            assert_eq!(Path::new(file).components().count(),1);
            assert!(file.ends_with(".png")&&!title.trim().is_empty());
            let rgba=image::open(folder.join(file)).expect("actual supplied original abstract layer").into_rgba8();
            assert_eq!(rgba.dimensions(),ART);
            layer(&shot.session,title,rgba);count+=1;
        }
        assert!((4..=7).contains(&count));
        shot.session.fit_view();shot.settle();
        shot
    }
}

#[test]
#[ignore="explicit native headless video, original blank scratch and synthetic pressure input; never tablet"]
fn menrva_readme_native_live_oil_video(){
    use menrva_core::live_oil::OilReliefPreset;
    let out=PathBuf::from(std::env::var_os("MENRVA_SHOWCASE_VIDEO").expect("fresh video directory"));
    std::fs::create_dir_all(&out).unwrap();
    let mut shot=Shot::blank_native(480,320);
    shot.choose_visible(crate::workspace::Preset::BrushMaterial);
    // Prepare the fresh scratch's brush colour/size, not an editable user asset.
    shot.ui.colours.set_rgb(&shot.session,0xA86136);
    shot.session.set_brush_size(0.68);
    shot.session.set_brush_opacity(1.);
    shot.settle();
    assert_eq!(shot.demo_current_painted(),0);
    assert!(!shot.session.has_private_oil_material_for_export());
    let paper=shot.demo_paper_rect();
    let blank_frame=shot.region_bytes(paper);
    let edits=shot.session.edits();
    shot.start_recording(&out.join("oil-live-relief.mp4"));
    shot.hold_frames(12);
    shot.demo_brush_plus();
    shot.tap_label(menrva_core::tr("Live Oil / Body"));
    assert_eq!(shot.session.live_oil_preset(),Some(OilReliefPreset::Body));
    assert_eq!(shot.session.edits(),edits,"activating relief itself does not paint");
    shot.demo_material_stroke((100.,78.),(352.,82.),(0.24,0.93),7.,0.15);
    assert!(shot.session.has_private_oil_material_for_export(),"retained actual private oil owner");
    let first=shot.demo_current_painted();
    shot.demo_material_stroke((116.,145.),(350.,153.),(0.85,0.36),11.,0.4);
    assert!(shot.demo_current_painted()>first);
    shot.demo_brush_plus();
    shot.tap_label(menrva_core::tr("Live Oil / Flat bristles"));
    assert_eq!(shot.session.live_oil_preset(),Some(OilReliefPreset::BristleFlat));
    shot.demo_material_stroke((108.,230.),(355.,218.),(0.29,0.86),9.,0.42);
    assert_ne!(shot.region_bytes(paper),blank_frame,"actual rendered scratch changed");
    assert!(shot.session.has_private_oil_material_for_export());
    assert_eq!(shot.gpu.errors(),0);
    shot.hold_frames(24);
    shot.finish_recording();
    println!("NATIVE_VIDEO oil-live-relief: actual Brushes+ Body and Flat modes, three committed sample strokes, retained private oil, no tablet claim.");
}

#[test]
#[ignore="explicit native headless video, finite illustrative Wet Material on new blank sRGB only"]
fn menrva_readme_native_wet_material_video(){
    let out=PathBuf::from(std::env::var_os("MENRVA_SHOWCASE_VIDEO").expect("fresh video directory"));
    std::fs::create_dir_all(&out).unwrap();
    let mut shot=Shot::blank_native(480,320);
    shot.choose_visible(crate::workspace::Preset::Studio);
    shot.session.set_brush_size(0.35);
    shot.session.set_brush_opacity(1.);
    shot.settle();
    let paper=shot.demo_paper_rect();
    let blank_frame=shot.region_bytes(paper);
    assert_eq!(shot.demo_current_painted(),0);
    assert!(!shot.session.has_private_oil_material_for_export());
    let edits=shot.session.edits();
    shot.start_recording(&out.join("oil-wet-material.mp4"));
    shot.hold_frames(10);
    shot.demo_open_atelier();
    shot.tap_label(menrva_core::tr("Wet Material"));
    shot.demo_scroll_until_label("Continuous bristle contact");
    shot.tap_label(menrva_core::tr("Continuous bristle contact"));
    shot.demo_scroll_until_label("Activate / apply draft");
    shot.tap_label(menrva_core::tr("Activate / apply draft"));
    assert!(shot.session.wet_material_settings().is_some_and(|s|s.continuous_contact));
    assert_eq!(shot.session.edits(),edits);
    assert_eq!(shot.demo_current_painted(),0);
    assert!(!shot.session.has_private_oil_material_for_export(),"activation does not mint material");
    shot.hold_frames(14);
    shot.tap_label(menrva_core::tr("Close"));
    assert!(shot.ui.scientific_atelier.is_none());
    // Material commits on lift (not fabricated pre-lift visuals). Compact
    // independent strokes stay within the real 256-square ROI constraints.
    for (from,to,pressure,curve,lean) in [
        ((130.,88.),(203.,92.),(0.32,0.87),3.,0.3),
        ((155.,92.),(218.,140.),(0.79,0.48),6.,0.48),
        ((258.,197.),(333.,210.),(0.38,0.91),4.,0.36),
    ] {
        shot.demo_material_stroke(from,to,pressure,curve,lean);
        let r=shot.session.wet_material_receipt().expect("actual native material receipt");
        assert!(r.deposited>0&&r.continuous_dabs>0);
        assert!(!r.full_spectral,"this clip uses explicitly illustrative three-band material");
    }
    assert!(shot.session.has_private_oil_material_for_export());
    assert_ne!(shot.region_bytes(paper),blank_frame);
    let committed=shot.session.copy_canvas().expect("actual settled scratch pixels");
    let kept=shot.session.edits();
    shot.demo_open_atelier();
    shot.tap_label(menrva_core::tr("Wet Material"));
    shot.demo_scroll_until_label("Last committed material operation");
    assert!(shot.has_label(menrva_core::tr("Last committed material operation")));
    let receipt=shot.session.wet_material_receipt().unwrap();
    assert!(receipt.introduced>0&&receipt.deposited>0&&receipt.continuous_dabs>0);
    shot.hold_frames(24);
    shot.tap_label(menrva_core::tr("Close"));
    assert_eq!(shot.session.copy_canvas().unwrap(),committed);
    assert_eq!(shot.session.edits(),kept);
    assert_eq!(shot.gpu.errors(),0);
    shot.hold_frames(16);
    shot.finish_recording();
    println!("NATIVE_VIDEO oil-wet-material: actual explicit UI admission, finite illustrative virtual material, continuous settled dabs and retained receipt {:?}; no calibrated chemistry.",receipt);
}

#[test]
#[ignore="explicit native headless video, original abstract layered study and read-only actual analysis"]
fn menrva_readme_native_scientific_abstract_video(){
    let out=PathBuf::from(std::env::var_os("MENRVA_SHOWCASE_VIDEO").expect("fresh video directory"));
    let folder=PathBuf::from(std::env::var_os("MENRVA_SHOWCASE_ABSTRACT_ART").expect("original abstract layer directory"));
    std::fs::create_dir_all(&out).unwrap();
    let mut shot=Shot::demo_abstract_native(&folder);
    shot.choose_visible(crate::workspace::Preset::ScientificStudy);
    let original=shot.session.copy_canvas().expect("actual original abstract artwork");
    let edits=shot.session.edits();
    let original_layers=shot.session.layers();
    shot.start_recording(&out.join("scientific-atelier.mp4"));
    shot.hold_frames(14);
    shot.demo_open_atelier();
    shot.demo_wait_for_label("Scale ladder");
    assert!(shot.texts.iter().any(|(s,_)|s.contains("960×640")),"actual bound abstract source receipt");
    shot.hold_frames(18);
    let analysis_rect=Rect::from_min_max(Pos2::new(18.,132.),Pos2::new(970.,770.));
    let scale_pixels=shot.region_bytes(analysis_rect);
    let stills=out.join("abstract-scientific-stills");
    std::fs::create_dir(&stills).expect("fresh actual abstract scientific PNG directory");
    shot.capture(&stills,"08-scientific-abstract-scale.png");
    shot.tap_label(menrva_core::tr("Values"));
    shot.demo_wait_for_label("Weighted luminance distribution");
    let values_pixels=shot.region_bytes(analysis_rect);
    shot.capture(&stills,"09-scientific-abstract-values.png");
    assert_ne!(scale_pixels,values_pixels,"actual value-map/histogram user view changed");
    shot.hold_frames(18);
    shot.tap_label(menrva_core::tr("Edges"));
    shot.demo_wait_for_label("Separate luminance and chromatic edges");
    assert_ne!(shot.region_bytes(analysis_rect),values_pixels,"actual edge-map user view changed");
    shot.capture(&stills,"10-scientific-abstract-edges.png");
    shot.hold_frames(18);
    shot.tap_label(menrva_core::tr("Regions"));
    shot.demo_wait_for_label("Compare two chosen regions");
    shot.hold_frames(18);
    shot.tap_label(menrva_core::tr("Close"));
    shot.hold_frames(20);
    assert_eq!(shot.session.copy_canvas().unwrap(),original);
    assert_eq!(shot.session.edits(),edits);
    assert_eq!(shot.session.layers(),original_layers);
    assert_eq!(shot.gpu.errors(),0);
    shot.finish_recording();
    println!("NATIVE_VIDEO scientific-atelier: actual original abstract layers, bounded source, linear-Y scale and value histogram, separate luma/chroma edges, region comparison; exact artwork bytes and edits unchanged.");
}
