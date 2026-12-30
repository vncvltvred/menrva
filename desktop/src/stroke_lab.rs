//! Studio conformance, explicit bounded background native comparison. This panel
//! never edits a brush or artwork.
use egui::{Color32, Id, Pos2, Rect, Sense, TextureHandle, pos2, vec2};
use menrva_core::{
    CanvasSession,
    stroke_lab::{self, Report, Scenario, Side},
    tr,
};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

pub(super) struct Panel {
    open: bool,
    scenario: Scenario,
    diameter: u8,
    generation: u64,
    pending: Option<(u64, mpsc::Receiver<Result<Report, stroke_lab::Error>>)>,
    report: Option<Report>,
    textures: [Option<TextureHandle>; 2],
    index: [usize; 2],
    message: Option<String>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            scenario: Scenario::Pressure,
            diameter: 32,
            generation: 0,
            pending: None,
            report: None,
            textures: [None, None],
            index: [0, 0],
            message: None,
        }
    }
}
impl Panel {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
    pub(super) fn open(&mut self) {
        self.open = true;
    }
    pub(super) fn close(&mut self) {
        self.open = false;
        self.generation = self.generation.wrapping_add(1);
        self.report = None;
        self.textures = [None, None];
        self.message = None;
        // Keep a pending receiver until its bounded job returns, preventing
        // rapid close/open from queuing abandoned jobs.
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some((generation, rx)) = &self.pending else {
            return;
        };
        let generation = *generation;
        match rx.try_recv() {
            Ok(result) => {
                self.pending = None;
                if generation != self.generation {
                    return;
                }
                match result {
                    Ok(report) => {
                        let picture = |name: &str, side: &Side| {
                            let img = &side.image;
                            ctx.load_texture(
                                name,
                                egui::ColorImage::from_rgba_premultiplied(
                                    [img.width as usize, img.height as usize],
                                    &img.rgba,
                                ),
                                egui::TextureOptions::LINEAR,
                            )
                        };
                        self.textures = [
                            Some(picture("lab original", &report.original)),
                            Some(picture("lab current", &report.current)),
                        ];
                        self.index = [0, 0];
                        self.report = Some(report);
                    }
                    Err(error) => self.message = Some(tr(error.message()).to_owned()),
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                if generation == self.generation {
                    self.message = Some(tr("The conformance worker stopped.").to_owned());
                }
            }
            Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
        }
    }
    fn run(&mut self, session: &Arc<CanvasSession>) {
        if self.pending.is_some() {
            return;
        }
        self.report = None;
        self.textures = [None, None];
        self.message = None;
        let (send, rx) = mpsc::channel();
        let session = Arc::clone(session);
        let scenario = self.scenario;
        let diameter = self.diameter;
        match std::thread::Builder::new().name("stroke conformance".into()).spawn(move || {
            let result = session.studio_stroke_lab(scenario, diameter);
            let _ = send.send(result);
        }) {
            Ok(_) => self.pending = Some((self.generation, rx)),
            Err(_) => self.message = Some(tr("Could not start the conformance worker.").to_owned()),
        }
    }
    pub(super) fn show(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) {
        self.poll(ctx);
        if crate::ui::escape(ctx) && ctx.memory(|m| m.focused().is_none()) {
            self.close();
            return;
        }
        let screen = ctx.content_rect();
        let mut close = false;
        let mut run = false;
        let width = (screen.width() - 24.0).clamp(1.0, 1120.0);
        let height = (screen.height() - 24.0).max(1.0);
        let id = Id::unique("stroke conformance lab");
        // Native Modal separates its full-screen shield from ordinary foreground
        // content. Keep the default Foreground order so the recipe ComboBox's
        // own Foreground popup can appear above the modal instead of below an
        // opaque Tooltip-layer shield.
        egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_size(vec2(width,height)).fade_in(false))
            .frame(egui::Frame::NONE)
            .backdrop_color(if crate::look::light(){Color32::from_gray(245)}else{Color32::from_gray(31)})
            .show(ctx,|ui|{
                ui.set_width(width);
                ui.set_height(height);
                egui::ScrollArea::vertical().auto_shrink([false,false]).max_height(height).show(ui,|ui|{
                    ui.heading(tr("Stroke Conformance Lab"));
                    ui.horizontal_wrapped(|ui|{
                        run=ui.add_enabled(self.pending.is_none(),egui::Button::new(tr("Run comparison"))).clicked();
                        close=ui.button(tr("Close lab")).clicked();
                        if self.pending.is_some(){ui.spinner();}
                    });
                    ui.small(tr("Compares the brush when Studio opened with its current edits. No canvas or brush changes. Synthetic input; neutral app settings; ordinary native single brush only."));
                    ui.add_enabled_ui(self.pending.is_none(),|ui|{
                        egui::ComboBox::from_id_salt("stroke recipe").selected_text(tr(self.scenario.name())).show_ui(ui,|ui|{
                            for scenario in Scenario::ALL{ui.selectable_value(&mut self.scenario,scenario,tr(scenario.name()));}
                        });
                        ui.add(egui::Slider::new(&mut self.diameter,8..=96).text(tr("Nominal diameter (canvas pixels)")));
                    });
                    ui.label(tr(self.scenario.description()));
                    if let Some(message)=&self.message{ui.label(message);}
                    if let Some(report)=&self.report{
                        ui.separator();
                        ui.label(format!("{} • {} • {} px • Seed {:08X}",report.name,tr(report.scenario.name()),report.diameter,report.seed));
                        ui.small(if report.scenario.tilt_known(){tr("Synthetic tilt and orientation known")}else{tr("No tilt or orientation reported")});
                        ui.label(if report.same_final_stamps{tr("Exact same finalized native dab records")}else{tr("Finalized native dab records differ")});
                        ui.small(tr("Images use these final dabs, actual sources and the ordinary native preview renderer on a blank canvas. Wet preview follows the brush's preview setting; no artwork pickup, physical device calibration or material simulation. Matching dab records can still paint different source masks."));
                        let draw=|ui:&mut egui::Ui,title:&str,side:&Side,texture:Option<&TextureHandle>,index:&mut usize|{
                            ui.strong(tr(title));
                            if let Some(tex)=texture{
                                let w=ui.available_width().max(0.0);
                                let(rect,_)=ui.allocate_exact_size(vec2(w,w*324.0/1060.0),Sense::hover());
                                ui.painter().rect_filled(rect,4,Color32::from_gray(30));
                                ui.painter().image(tex.id(),rect,Rect::from_min_max(Pos2::ZERO,pos2(1.0,1.0)),Color32::WHITE);
                            }
                            let s=&side.summary;
                            ui.label(format!("{} samples · {:.0} ms · {:.2} px path · {} dabs",s.samples,s.duration_ms,s.path_px,s.dabs));
                            if let Some([lo,hi])=s.radius{ui.label(format!("Radius {:.2}–{:.2} px",lo,hi));}
                            if let Some([lo,hi])=s.alpha{ui.label(format!("Dab alpha {:.3}–{:.3} (before stroke opacity)",lo,hi));}
                            if s.clipped_bounds>0{ui.small(format!("{} dab bounding boxes cross the preview edge; trace includes them.",s.clipped_bounds));}
                            if !side.dabs.is_empty(){
                                *index=(*index).min(side.dabs.len()-1);
                                ui.add(egui::Slider::new(index,0..=side.dabs.len()-1).text(tr("Dab index")));
                                let Some(d)=side.dabs.get(*index) else{return};
                                ui.small(format!("x {:.2}  y {:.2}  radius {:.2}  α {:.3}",d.center[0],d.center[1],d.radius,d.alpha));
                                ui.small(format!("angle {:.2} rad  roundness {:.2}  transfer {:.3} • {:.2} px, {:.0} ms",d.angle,d.roundness,d.transfer,d.distance,d.time_ms));
                            }
                        };
                        if ui.available_width()>700.0{
                            let [a,b]=&mut self.index;
                            ui.columns_const(|[opened,current]|{
                                draw(opened,"Studio opened",&report.original,self.textures[0].as_ref(),a);
                                draw(current,"Current draft",&report.current,self.textures[1].as_ref(),b);
                            });
                        }else{
                            draw(ui,"Studio opened",&report.original,self.textures[0].as_ref(),&mut self.index[0]);
                            draw(ui,"Current draft",&report.current,self.textures[1].as_ref(),&mut self.index[1]);
                        }
                    }
                });
            });
        if close {
            self.close();
        } else if run {
            self.run(session);
        }
    }
}
