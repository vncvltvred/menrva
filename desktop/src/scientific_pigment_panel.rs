//! Explicit local pigment-mixture reference. The coefficient samples are
//! either authored virtual inputs or user-declared measured K/S in mm^-1.
//! Physical pigment identity is not inferred from RGB, a Munsell chip, or
//! a single reflectance. The sole optional painting action returns an
//! in-gamut sRGB preview to the ordinary native color owner. It is not a
//! persistent spectrum on a document or a brush/paint chemistry change.

use egui::{Color32,ComboBox,Rect,Sense,Stroke,TextEdit,Ui,pos2,vec2};
use procraft_core::{
    pigment_mixture::{self as mix,DisplayReference,FilmResult,Mixture,Origin,Pigment,Portion,Protocol,Spectrum,Units},
    munsell::{
        measurement::{Backing as MeasuredBacking,Geometry,Method,Origin as MeasureOrigin,Uv},
        spectral::{Illuminant,Observer,Official,Reflectance,read_file},
    },
    tr,
};

const SLOTS:usize=4;
const MODEL_MEDIUM:&str="Authored virtual common medium (fixed state)";
const MODEL_METHOD:&str="Same synthetic coefficient-volume basis";
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum GroundMode{#[default] Ideal,Imported}

struct Report {
    mixture:Mixture,
    film:FilmResult,
    ground:Spectrum,
    display:Option<DisplayReference>,
    display_error:Option<String>,
}
impl Report{
    fn text(&self,light:Option<&Illuminant>,observer:Option<&Observer>,ground_description:&str)->String{
        let p=self.mixture.protocol();
        let mut text=format!(
            "Spectral pigment-mixture reference (not a real pigment identification or calibrated surface)\n{}\n{}\nMedium/state: {}\nProtocol: {}\nThickness: {:.12}\nGround: {}\n",
            p.origin().label(),p.units().label(),p.medium_state(),p.method_id(),self.film.thickness,ground_description
        );
        for c in self.mixture.components(){
            text.push_str(&format!("Constituent: {} · normalized volume fraction {:.15} · {:?}\n",
                c.pigment.name(),c.volume_fraction,
                match c.pigment.route(){
                    mix::Route::ExplicitCoefficients=>"explicit source coefficients",
                    mix::Route::ImportedCsv=>"imported coefficient CSV",
                    mix::Route::FittedDrawdown(_)=>"two-backing fitted coefficients",
                }));
        }
        if let Some(l)=light{text.push_str(&format!("Light: {}\n",l.receipt().description()));}
        if let Some(o)=observer{text.push_str(&format!("Observer: {}\n",o.receipt().description()));}
        if let Some(d)=self.display{
            text.push_str(&format!(
                "Sampled relative XYZ (Yw=100): {:?}\nSampled white: {:?}\nBradford corrected D65 XYZ: {:?}\nLinear sRGB before clipping: {:?}\nDisplay #{:06X} · {}\n",
                d.sampled.object,d.sampled.white,d.adapted_xyz,d.linear_srgb,d.rgb,
                if d.in_gamut{"in sRGB model gamut"}else{"clipped preview only"}
            ));
        }else{text.push_str("No authorized standard sRGB preview from these inputs.\n");}
        text.push_str("nm\tK_mix\tS_mix\tground reflectance\tmodel reflection\tfilm absorption\tground absorption");
        for c in self.mixture.components(){
            text.push_str(&format!("\t{} K\t{} S",c.pigment.name(),c.pigment.name()));
        }
        text.push('\n');
        let c=self.mixture.coefficients();
        for (i,nm) in mix::wavelengths().into_iter().enumerate(){
            let (Some(k),Some(s),Some(g),Some(r),Some(a),Some(b))=(c.absorption().get(i),c.scattering().get(i),
                self.ground.get(i),self.film.reflectance.get(i),self.film.film_absorption.get(i),self.film.backing_absorption.get(i))
            else{continue;};
            text.push_str(&format!("{nm}\t{k:.15}\t{s:.15}\t{g:.15}\t{r:.15}\t{a:.15}\t{b:.15}"));
            for component in self.mixture.components(){
                let c=component.pigment.coefficients();
                if let (Some(k),Some(s))=(c.absorption().get(i),c.scattering().get(i)){
                    text.push_str(&format!("\t{k:.15}\t{s:.15}"));
                }
            }
            text.push('\n');
        }
        text
    }
}

pub(crate) struct PigmentPanel{
    origin:Origin,medium:String,method:String,confirmed:bool,protocol:Option<Protocol>,
    pigments:[Option<Pigment>;SLOTS],weights:[f64;SLOTS],thickness:f64,
    ground_mode:GroundMode,ideal_ground:f64,ground:Option<Reflectance>,
    ground_geometry:Geometry,ground_uv:Uv,ground_setup:String,ground_origin:MeasureOrigin,ground_confirm:bool,
    light:Option<Illuminant>,observer:Option<Observer>,report:Option<Report>,status:Option<String>,
    #[cfg(test)] calculate_rect:Option<Rect>,
    #[cfg(test)] apply_rect:Option<Rect>,
    #[cfg(test)] copy_rect:Option<Rect>,
    #[cfg(test)] solo_rect:Option<Rect>,
}
impl Default for PigmentPanel{
    fn default()->Self{
        let mut p=Self{origin:Origin::Model,medium:MODEL_MEDIUM.into(),method:MODEL_METHOD.into(),
            confirmed:true,protocol:None,pigments:Default::default(),weights:[1.,1.,0.,0.],thickness:0.6,
            ground_mode:GroundMode::Ideal,ideal_ground:0.90,ground:None,ground_geometry:Geometry::Unknown,
            ground_uv:Uv::Unknown,ground_setup:String::new(),ground_origin:MeasureOrigin::Synthetic,ground_confirm:false,
            light:None,observer:None,report:None,status:None,
            #[cfg(test)] calculate_rect:None,#[cfg(test)] apply_rect:None,
            #[cfg(test)] copy_rect:None,#[cfg(test)] solo_rect:None,
        };
        p.synthetic();
        p
    }
}
fn example(i:usize,p:&Protocol)->Option<Pigment>{
    let (name,c)=mix::authored_virtual_coefficients(i)?;
    Pigment::new(name,p.clone(),c).ok()
}
fn source_label(name:&str)->String{
    // The actual chosen file's basename; no path leakage or fake material
    // label. Strip control characters only for presentation.
    name.chars().filter(|c|!c.is_control()).take(100).collect()
}

impl PigmentPanel{
    fn changed(&mut self){self.report=None;self.status=None;}
    fn synthetic(&mut self){
        let Ok(p)=Protocol::new(Units::VirtualInverseLength,Origin::Model,MODEL_MEDIUM,MODEL_METHOD)else{return;};
        self.origin=Origin::Model;self.medium=MODEL_MEDIUM.into();self.method=MODEL_METHOD.into();self.confirmed=true;
        self.pigments=std::array::from_fn(|i|example(i,&p));self.protocol=Some(p);
        self.weights=[1.,1.,0.,0.];self.thickness=0.6;
        self.changed();
    }
    fn draft_protocol(&self)->Option<Protocol>{
        if !self.confirmed{return None;}
        let units=if self.origin==Origin::Model{Units::VirtualInverseLength}else{Units::PerMillimeter};
        Protocol::new(units,self.origin,&self.medium,&self.method).ok()
    }
    fn protocol_current(&self)->bool{
        self.draft_protocol().as_ref().is_some_and(|p|self.protocol.as_ref()==Some(p))
    }
    fn accept_protocol(&mut self){
        if let Some(p)=self.draft_protocol(){
            if self.protocol.as_ref()!=Some(&p){
                self.protocol=Some(p);self.pigments=Default::default();self.weights=[0.;SLOTS];self.changed();
                self.thickness=if self.origin==Origin::Model{0.6}else{0.050};
                self.status=Some(tr("New protocol; import its own compatible coefficient tables.").into());
            }
        }
    }
    fn import_coefficients(&mut self,i:usize,name:&str,bytes:&[u8])->Result<(),String>{
        if !self.protocol_current(){return Err(tr("Apply the explicit protocol before importing.").into());}
        let p=self.protocol.clone().ok_or_else(||tr("No admitted protocol").to_owned())?;
        if self.pigments.get(i).is_none(){return Err(tr("Unknown pigment slot").into());}
        let admitted=Pigment::from_csv(&source_label(name),p,bytes).map_err(|e|e.to_string())?;
        if let Some(slot)=self.pigments.get_mut(i){*slot=Some(admitted);}
        if let Some(weight)=self.weights.get_mut(i){if *weight==0.{*weight=1.;}}
        self.changed();
        Ok(())
    }
    fn import_ground(&mut self,name:&str,bytes:&[u8])->Result<(),String>{
        let method=Method::new(self.ground_geometry,MeasuredBacking::Opaque,self.ground_uv,&self.ground_setup).map_err(|e|e.message().to_owned())?;
        if !method.complete()||!self.ground_confirm{
            return Err(tr("Declare complete geometry, UV, setup and bounded opaque backing first.").into());
        }
        let value=Reflectance::from_csv(&source_label(name),bytes,method,self.ground_origin,true).map_err(|e|e.message().to_owned())?;
        self.ground=Some(value);self.ground_mode=GroundMode::Imported;self.changed();Ok(())
    }
    fn import_light(&mut self,name:&str,bytes:&[u8])->Result<(),String>{
        let l=Illuminant::from_csv(&source_label(name),bytes).map_err(|e|e.message().to_owned())?;
        if l.receipt().official()!=Some(Official::D65){
            return Err(tr("Not the exact official CIE D65 table; no display proof admitted.").into());
        }
        self.light=Some(l);self.changed();Ok(())
    }
    fn import_observer(&mut self,name:&str,bytes:&[u8])->Result<(),String>{
        let o=Observer::from_csv(&source_label(name),bytes).map_err(|e|e.message().to_owned())?;
        if o.verified_cie()!=Some(Official::Cie1931){
            return Err(tr("Not the exact original CIE 1931 2° table; no display proof admitted.").into());
        }
        self.observer=Some(o);self.changed();Ok(())
    }
    fn pick_bytes(title:&str)->Option<Result<(String,Vec<u8>),String>>{
        let (path,name)=crate::files::pick_path(title)?;
        Some(read_file(&path).map(|b|(name,b)).map_err(|e|e.message().to_owned()))
    }
    fn notice(&mut self,result:Result<(),String>){
        self.status=Some(match result{Ok(())=>tr("Admitted; calculate the updated mixture.").into(),Err(e)=>e});
    }
    fn ready(&self)->bool{
        self.protocol_current()&&self.pigments.iter().zip(self.weights).any(|(p,w)|p.is_some()&&w>0.)
            &&self.pigments.iter().zip(self.weights).all(|(p,w)|p.is_some()||w==0.)
            &&(self.ground_mode==GroundMode::Ideal||self.ground.is_some())
    }
    fn ground_now(&self)->Option<Spectrum>{
        match self.ground_mode{
            GroundMode::Ideal=>Some([self.ideal_ground;mix::N]),
            GroundMode::Imported=>self.ground.as_ref().map(|s|*s.values()),
        }
    }
    fn ground_description(&self)->String{
        match self.ground_mode{
            GroundMode::Ideal=>format!("Authored ideal uniform passive backing fraction {:.12}; not measured",self.ideal_ground),
            GroundMode::Imported=>self.ground.as_ref().map(|g|g.description()).unwrap_or_else(||"No admitted backing spectrum".into()),
        }
    }
    fn calculate(&mut self){
        self.report=None;
        if !self.ready(){self.status=Some(tr("No complete admitted mixture.").into());return;}
        let result=(||->Result<Report,String>{
            let portions:Vec<_>=self.pigments.iter().zip(self.weights).filter_map(|(p,volume)|p.as_ref().map(|pigment|Portion{pigment,volume})).collect();
            let mixture=Mixture::new(&portions).map_err(|e|e.to_string())?;
            let ground=self.ground_now().ok_or_else(||tr("No ground").to_owned())?;
            let film=mixture.film(self.thickness,&ground).map_err(|e|e.to_string())?;
            let mut report=Report{mixture,film,ground,display:None,display_error:None};
            if let (Some(l),Some(o))=(&self.light,&self.observer){
                // In addition to admission, verify the exact typed owner at
                // each calculation. Never trust a user filename or label.
                if l.receipt().official()==Some(Official::D65)&&o.verified_cie()==Some(Official::Cie1931){
                    match mix::relative_response(&report.film.reflectance,l.values(),o.values()).and_then(mix::d65_display_reference){
                        Ok(d)=>report.display=Some(d),
                        Err(e)=>report.display_error=Some(e.to_string()),
                    }
                }
            }
            Ok(report)
        })();
        match result{Ok(report)=>{self.report=Some(report);self.status=None;},Err(e)=>self.status=Some(e)}
    }


    #[cfg(test)]
    pub(crate) fn fixture_original_pair(&mut self,light:&std::path::Path,observer:&std::path::Path)->Result<(),String>{
        self.weights=[0.,0.,1.,0.];
        let l=read_file(light).map_err(|e|e.message().to_owned())?;
        let o=read_file(observer).map_err(|e|e.message().to_owned())?;
        self.import_light("Original official D65",&l)?;
        self.import_observer("Original official 1931 2 degree",&o)?;
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn fixture_rgb(&self)->Option<u32>{
        let d=self.report.as_ref()?.display?;
        d.in_gamut.then_some(d.rgb)
    }
    #[cfg(test)]
    pub(crate) fn fixture_apply_rect(&self)->Option<Rect>{self.apply_rect}
    #[cfg(test)]
    pub(crate) fn fixture_calculate_rect(&self)->Option<Rect>{self.calculate_rect}

    pub(crate) fn show(&mut self,ui:&mut Ui,allow_preview_color:bool)->Option<u32>{
        #[cfg(test)]{
            self.calculate_rect=None;self.apply_rect=None;self.copy_rect=None;self.solo_rect=None;
        }
        ui.heading(tr("Spectral Pigment Lab"));
        ui.label(tr("Separate wavelength-dependent absorption K and scattering S, mixed as declared volume parts. Finite homogeneous diffuse films: not real paint identification, calibrated pigment chemistry, bristle or oil-storage state. Nothing is painted by this study."));
        ui.small(tr("The original synthetic set is a numerical illustration, not a catalog of physical artist pigments. For your own measured coefficients use an independently determined compatible preparation and separate K/S, never RGB or a single opaque reflectance."));
        if ui.button(tr("Load original synthetic set (replace pigment slots)")).clicked(){self.synthetic();}

        ui.collapsing(tr("Create or change common pigment protocol"),|ui|{
            let mut dirty=false;
            let prior_origin=self.origin;
            ui.horizontal_wrapped(|ui|{
                dirty|=ui.selectable_value(&mut self.origin,Origin::Model,tr("Virtual model")).changed();
                dirty|=ui.selectable_value(&mut self.origin,Origin::DeclaredMeasured,tr("Declared measured / mm")).changed();
            });
            if prior_origin!=self.origin {
                self.medium.clear();self.method.clear();self.confirmed=false;dirty=true;
            }
            ui.small(if self.origin==Origin::Model{tr("Virtual K,S and thickness")}else{tr("Effective K,S in mm⁻¹; positive thickness in mm; declarations are not device-verified.")});
            let medium_changed=field(ui,tr("Common binder/formulation/film state"),&mut self.medium,128);
            let method_changed=field(ui,tr("Common preparation, concentration basis & measurement/model protocol"),&mut self.method,128);
            if medium_changed||method_changed{self.confirmed=false;dirty=true;}
            dirty|=ui.checkbox(&mut self.confirmed,tr("Confirm compatible passive diffuse, nonfluorescent, non-emissive constituents and explicit volume-part basis.")).changed();
            if dirty{self.changed();}
            if ui.add_enabled(self.draft_protocol().is_some()&&!self.protocol_current(),egui::Button::new(tr("Apply protocol and clear pigment slots"))).clicked(){self.accept_protocol();}
        });
        if let Some(p)=&self.protocol{
            ui.small(format!("{} · {}\n{} · {}",p.origin().label(),p.units().label(),p.medium_state(),p.method_id()));
            ui.small(format!("CSV: {} · {}",p.units().csv_header(),tr("81 exact ascending 5 nm rows, 380–780; no extrapolation")));
        }
        if !self.protocol_current(){ui.label(tr("Unapplied draft: calculate and preview use unavailable until the common protocol is applied."));}

        ui.separator();ui.strong(tr("Constituents · relative volume parts"));
        for i in 0..SLOTS{
            // Each slot owns the actual source and its amount. The full
            // slot list is bounded (four); never infer absent samples.
            let label=self.pigments.get(i).and_then(Option::as_ref).map_or_else(||tr("No source").to_owned(),|p|p.name().to_owned());
            let active=self.pigments.get(i).is_some_and(Option::is_some);
            ui.push_id(("mixture source",i),|ui|{
                ui.horizontal_wrapped(|ui|{
                    ui.label(format!("{} · {label}",i+1));
                    if ui.add_enabled(self.protocol_current(),egui::Button::new(tr("Import K/S CSV"))).clicked()
                        &&let Some(chosen)=Self::pick_bytes(tr("Choose actual local pigment K/S table")){
                        let outcome=chosen.and_then(|(name,bytes)|self.import_coefficients(i,&name,&bytes));self.notice(outcome);
                    }
                    if ui.add_enabled(active,egui::Button::new(tr("Clear"))).clicked(){
                        if let Some(s)=self.pigments.get_mut(i){*s=None;}
                        if let Some(w)=self.weights.get_mut(i){*w=0.;}
                        self.changed();
                    }
                });
                ui.horizontal_wrapped(|ui|{
                    if let Some(w)=self.weights.get_mut(i){
                        if ui.add_enabled(active,egui::DragValue::new(w).range(0.0..=10000.).speed(0.05).suffix(tr(" vol parts"))).changed(){self.changed();}
                    }
                    let solo=ui.add_enabled(active,egui::Button::new(tr("Solo sample")));
                    #[cfg(test)]if i==0{self.solo_rect=Some(solo.rect);}
                    if solo.clicked(){
                        for (n,w) in self.weights.iter_mut().enumerate(){*w=if n==i{1.}else{0.};}
                        self.changed();
                    }
                });
            });
        }
        if ui.button(tr("Equal parts for loaded samples")).clicked(){
            for (w,p) in self.weights.iter_mut().zip(&self.pigments){*w=if p.is_some(){1.}else{0.};}
            self.changed();
        }
        let units=if self.protocol.as_ref().is_some_and(|p|p.units()==Units::PerMillimeter){tr("mm")}else{tr("virtual length")};
        if ui.add(egui::DragValue::new(&mut self.thickness).range(0.0..=mix::MAX_THICKNESS).speed(0.001).prefix(tr("Film thickness ")).suffix(format!(" {units}"))).changed(){self.changed();}

        ui.separator();ui.strong(tr("Opaque backing"));
        ui.horizontal_wrapped(|ui|{
            let before=self.ground_mode;
            ui.selectable_value(&mut self.ground_mode,GroundMode::Ideal,tr("Ideal uniform"));
            ui.add_enabled_ui(self.ground.is_some(),|ui|{ui.selectable_value(&mut self.ground_mode,GroundMode::Imported,tr("Imported spectrum"));});
            if self.ground_mode!=before{self.changed();}
        });
        if self.ground_mode==GroundMode::Ideal{
            ui.small(tr("Ideal wavelength-independent reflectance fraction, not measured paint or an RGB ground."));
            ui.horizontal_wrapped(|ui|{
                for (word,value) in [(tr("Black"),0.),(tr("Mid"),0.5),(tr("White"),1.)]{
                    if ui.button(word).clicked(){self.ideal_ground=value;self.changed();}
                }
                if ui.add(egui::DragValue::new(&mut self.ideal_ground).range(0.0..=1.).speed(0.01)).changed(){self.changed();}
            });
        }else if let Some(g)=&self.ground{ui.small(g.description());}
        ui.collapsing(tr("Import actual declared/model ground spectrum"),|ui|{
            ui.small(tr("Original strict reflectance CSV, fraction or percent, same 81-point grid. Declare actual ground preparation and geometry; the application does not verify measurement hardware."));
            let prior=(self.ground_geometry,self.ground_uv,self.ground_setup.clone(),self.ground_origin);
            choose(ui,"pigment_ground_geometry",&mut self.ground_geometry,&Geometry::ALL,Geometry::label);
            choose(ui,"pigment_ground_uv",&mut self.ground_uv,&Uv::ALL,Uv::label);
            field(ui,tr("Backing setup ID"),&mut self.ground_setup,96);
            ui.horizontal_wrapped(|ui|{
                ui.selectable_value(&mut self.ground_origin,MeasureOrigin::Declared,tr("Declared measured"));
                ui.selectable_value(&mut self.ground_origin,MeasureOrigin::Synthetic,tr("Synthetic"));
            });
            if prior.0!=self.ground_geometry||prior.1!=self.ground_uv||prior.2!=self.ground_setup||prior.3!=self.ground_origin{
                self.ground_confirm=false;
            }
            ui.checkbox(&mut self.ground_confirm,tr("Confirm this is a passive opaque nonfluorescent non-emissive backing spectrum."));
            if ui.button(tr("Import backing CSV")).clicked()&&let Some(chosen)=Self::pick_bytes(tr("Choose local backing spectrum")){
                let result=chosen.and_then(|(name,bytes)|self.import_ground(&name,&bytes));self.notice(result);
            }
            if ui.add_enabled(self.ground.is_some(),egui::Button::new(tr("Remove imported backing"))).clicked(){
                self.ground=None;self.ground_mode=GroundMode::Ideal;self.changed();
            }
        });

        ui.separator();ui.strong(tr("Explicit standard display reference"));
        ui.small(tr("The model curve is available without colorimetric tables. For an sRGB swatch/paint color, import the two original CIE files below. Hash-verified original source tables only; no invented RGB-to-spectrum coefficients or assumed illuminant. Data not fetched by the application."));
        ui.horizontal_wrapped(|ui|{
            ui.hyperlink_to(tr("Official D65 dataset"),"https://doi.org/10.25039/CIE.DS.hjfjmt59");
            ui.hyperlink_to(tr("Official 1931 2° dataset"),"https://doi.org/10.25039/CIE.DS.xvudnb9b");
        });
        if ui.button(tr("Import original CIE D65 CSV")).clicked()&&let Some(chosen)=Self::pick_bytes(tr("Choose original CIE D65 standard illuminant")){
            let outcome=chosen.and_then(|(name,bytes)|self.import_light(&name,&bytes));self.notice(outcome);
        }
        if let Some(l)=&self.light{ui.small(l.receipt().description());}
        if ui.button(tr("Import original CIE 1931 2° CSV")).clicked()&&let Some(chosen)=Self::pick_bytes(tr("Choose original CIE 2 degree functions")){
            let outcome=chosen.and_then(|(name,bytes)|self.import_observer(&name,&bytes));self.notice(outcome);
        }
        if let Some(o)=&self.observer{ui.small(o.receipt().description());}
        if ui.add_enabled(self.light.is_some()||self.observer.is_some(),egui::Button::new(tr("Clear CIE inputs"))).clicked(){
            self.light=None;self.observer=None;self.changed();
        }
        ui.separator();
        let calculate=ui.add_enabled(self.ready(),egui::Button::new(tr("Calculate spectral mixture")));
        #[cfg(test)]{self.calculate_rect=Some(calculate.rect);}
        if calculate.clicked(){self.calculate();}
        if let Some(status)=&self.status{ui.label(status);}
        let Some(report)=&self.report else{return None;};
        ui.strong(tr("Calculated spectral film"));
        for item in report.mixture.components(){
            ui.small(format!("{}  ·  {:.3}%",item.pigment.name(),item.volume_fraction*100.));
        }
        plot(ui,&report.ground,&report.film.reflectance);
        ui.small(tr("Solid line: modeled film reflectance. Muted line: independently chosen opaque backing. One sample each 5 nm; no human-perception weighting of the curve."));
        if let Some(e)=&report.display_error{ui.label(e);}
        if let Some(d)=report.display{
            ui.horizontal_wrapped(|ui|{
                let (r,_)=ui.allocate_exact_size(vec2(72.,44.),Sense::hover());
                let [rr,g,b]=[16,8,0].map(|s|((d.rgb>>s)&255)as u8);
                ui.painter().rect_filled(r,4.,crate::colours::srgb([f32::from(rr)/255.,f32::from(g)/255.,f32::from(b)/255.]));
                if !d.in_gamut{
                    ui.painter().line_segment([r.left_bottom(),r.right_top()],Stroke::new(2.,Color32::WHITE));
                    ui.painter().line_segment([r.left_top(),r.right_bottom()],Stroke::new(2.,Color32::BLACK));
                }
                ui.label(format!("#{:06X} · {}",d.rgb,if d.in_gamut{tr("sRGB preview")}else{tr("Outside sRGB · clipped display preview only")}));
            });
            let numbers=|v:[f64;3]|format!("{:.7}  {:.7}  {:.7}",v[0],v[1],v[2]);
            ui.label(format!("{} {}",tr("Native sampled relative XYZ (Yw=100)"),numbers(d.sampled.object)));
            ui.label(format!("{} {}",tr("Sampled perfect-diffuser white"),numbers(d.sampled.white)));
            ui.small(format!("{} {}",tr("Bradford-corrected D65 XYZ"),numbers(d.adapted_xyz)));
            ui.small(format!("{} {}",tr("Linear sRGB before clipping"),numbers(d.linear_srgb)));
        }else{ui.label(tr("No standard swatch until both exact CIE files have been admitted and calculation succeeds."));}
        let copy=ui.button(tr("Copy model, source and spectral table"));
        #[cfg(test)]{self.copy_rect=Some(copy.rect);}
        if copy.clicked(){ui.ctx().copy_text(report.text(self.light.as_ref(),self.observer.as_ref(),&self.ground_description()));}
        let useable=allow_preview_color&&report.display.is_some_and(|d|d.in_gamut);
        let apply=ui.add_enabled(useable,egui::Button::new(tr("Use preview color (next sRGB paint color)")));
        #[cfg(test)]{self.apply_rect=Some(apply.rect);}
        if !useable{
            ui.small(tr("Requires exact in-sRGB numerical preview and an idle native sRGB paint canvas. No clipped-color, mask, non-sRGB profile, text or physical-material apply."));
        }else{
            ui.small(tr("Only your next sRGB brush color changes on explicit click, including existing RGB Live Oil. No paint is laid and no spectral or measured material is installed."));
        }
        if useable&&apply.clicked(){return report.display.map(|d|d.rgb);}
        None
    }
}

fn field(ui:&mut Ui,name:&str,text:&mut String,bound:usize)->bool{
    ui.label(name);
    ui.add(TextEdit::singleline(text).char_limit(bound).desired_width((ui.available_width()-8.).max(80.))).changed()
}
fn choose<T:Copy+PartialEq>(ui:&mut Ui,id:&str,value:&mut T,items:&[T],label:impl Fn(T)->&'static str){
    ComboBox::from_id_salt(id).selected_text(label(*value)).show_ui(ui,|ui|{
        for &item in items{ui.selectable_value(value,item,label(item));}
    });
}
fn plot(ui:&mut Ui,background:&Spectrum,reflection:&Spectrum){
    let (frame,_)=ui.allocate_exact_size(vec2(ui.available_width().clamp(40.,780.),170.),Sense::hover());
    let r=Rect::from_min_max(frame.min+vec2(26.,10.),frame.max-vec2(10.,25.));
    let p=ui.painter().with_clip_rect(frame.intersect(ui.clip_rect()));
    let ink=ui.visuals().text_color();
    for y in [0.,0.25,0.5,0.75,1.]{
        let at=r.bottom()-r.height()*y;
        p.line_segment([pos2(r.left(),at),pos2(r.right(),at)],Stroke::new(0.8,ink.gamma_multiply(0.25)));
        p.text(pos2(r.left()-3.,at),egui::Align2::RIGHT_CENTER,format!("{y:.2}"),egui::FontId::proportional(9.),ink);
    }
    let x=|i:usize|r.left()+r.width()*i as f32/(mix::N-1)as f32;
    for (i,n) in [(0,"380"),(40,"580"),(80,"780 nm")]{
        p.text(pos2(x(i),r.bottom()+4.),egui::Align2::CENTER_TOP,n,egui::FontId::proportional(10.),ink);
    }
    let curve=|samples:&Spectrum,stroke:Stroke|{
        for (i,(a,b)) in samples.iter().zip(samples.iter().skip(1)).enumerate(){
            let a=pos2(x(i),r.bottom()-r.height()*(*a as f32));
            let b=pos2(x(i+1),r.bottom()-r.height()*(*b as f32));
            p.line_segment([a,b],stroke);
        }
    };
    curve(background,Stroke::new(1.,ink.gamma_multiply(0.5)));
    curve(reflection,Stroke::new(2.,Color32::from_rgb(88,166,218)));
}

#[cfg(test)]
mod tests{
    use super::*;
    use egui::{Context,Event,Modifiers,OutputCommand,PointerButton,Pos2,RawInput};
    fn frame(ctx:&Context,p:&mut PigmentPanel,allow:bool,events:Vec<Event>)->(Option<u32>,Vec<OutputCommand>){
        let mut selected=None;
        let mut output=ctx.run_ui(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(1000.,2400.))),events,..Default::default()},|ui|selected=p.show(ui,allow));
        let drew=!output.shapes.is_empty();
        output.textures_delta.clear();
        assert!(drew);
        (selected,output.platform_output.commands)
    }
    fn click(ctx:&Context,p:&mut PigmentPanel,allow:bool,r:Rect)->(Option<u32>,Vec<OutputCommand>){
        let at=r.center();
        let events=|pressed|vec![Event::PointerMoved(at),Event::PointerButton{pos:at,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE}];
        assert_eq!(frame(ctx,p,allow,events(true)).0,None);
        let result=frame(ctx,p,allow,events(false));
        let _=frame(ctx,p,allow,vec![]);
        result
    }
    fn fake_light()->Vec<u8>{
        let mut s=String::from("wavelength_nm,relative_spd\n");
        for nm in mix::wavelengths(){s.push_str(&format!("{nm},1\n"));}
        s.into_bytes()
    }
    fn fake_observer()->Vec<u8>{
        let mut s=String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in mix::wavelengths(){s.push_str(&format!("{nm},1,1,1\n"));}
        s.into_bytes()
    }
    #[test]
    fn native_spectral_pigment_actual_virtual_mixture_curve_copy_and_no_fake_cie_apply(){
        let ctx=Context::default();crate::look::install_fonts(&ctx);
        let mut panel=PigmentPanel::default();
        assert!(panel.pigments.iter().all(Option::is_some));
        assert!(panel.report.is_none());
        assert!(panel.import_light("Official D65",&fake_light()).is_err());
        assert!(panel.import_observer("Official CIE 1931",&fake_observer()).is_err());
        for _ in 0..3{assert_eq!(frame(&ctx,&mut panel,true,vec![]).0,None);}
        let r=panel.calculate_rect.unwrap();
        assert_eq!(click(&ctx,&mut panel,true,r).0,None);
        let report=panel.report.as_ref().unwrap();
        assert_eq!(report.mixture.components().len(),2);
        assert!(report.display.is_none());
        let mixed=report.film.reflectance;
        assert!(mixed.windows(2).any(|w|w[0]!=w[1]));
        let expected=report.text(None,None,&panel.ground_description());
        let r=panel.copy_rect.unwrap();
        let (applied,commands)=click(&ctx,&mut panel,true,r);
        assert_eq!(applied,None);
        assert!(commands.iter().any(|c|matches!(c,OutputCommand::CopyText(s) if s==&expected)));
        let r=panel.apply_rect.unwrap();
        assert_eq!(click(&ctx,&mut panel,true,r).0,None,"no unverified CIE or guessed RGB applies");
        let r=panel.solo_rect.unwrap();
        assert_eq!(click(&ctx,&mut panel,true,r).0,None);
        assert!(panel.report.is_none());
        let r=panel.calculate_rect.unwrap();
        assert_eq!(click(&ctx,&mut panel,true,r).0,None);
        let now=panel.report.as_ref().unwrap();
        assert_eq!(now.mixture.components().len(),1);
        assert_ne!(now.film.reflectance,mixed);
        let before=now.film.reflectance;
        assert!(panel.import_coefficients(0,"bad",b"RGB,258").is_err());
        assert_eq!(panel.report.as_ref().unwrap().film.reflectance,before,"failed import retained prior actual source");
    }

    /// External original public CIE tables are not bundled or fabricated by
    /// this test. The existing Munsell parser verifies their exact SHA256.
    #[test]
    #[ignore="needs original local CIE D65 and 1931 2° files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_spectral_pigment_actual_official_table_gates_real_color_use(){
        let ctx=Context::default();crate::look::install_fonts(&ctx);
        let mut p=PigmentPanel::default();
        p.weights=[0.,0.,1.,0.]; // broad scatter original virtual endpoint
        let light=std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap();
        let observer=std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap();
        p.import_light("CIE D65 original",&read_file(std::path::Path::new(&light)).unwrap()).unwrap();
        p.import_observer("CIE 1931 original",&read_file(std::path::Path::new(&observer)).unwrap()).unwrap();
        for _ in 0..3{assert_eq!(frame(&ctx,&mut p,false,vec![]).0,None);}
        let r=p.calculate_rect.unwrap();
        assert_eq!(click(&ctx,&mut p,false,r).0,None);
        let d=p.report.as_ref().unwrap().display.unwrap();
        assert!(d.in_gamut);
        assert!(d.sampled.object.iter().all(|v|v.is_finite()));
        let r=p.apply_rect.unwrap();
        assert_eq!(click(&ctx,&mut p,false,r).0,None,"wrong canvas gate cannot apply actual color");
        // Exact source remains admitted after a failed replacement.
        assert!(p.import_light("CIE D65 misleading label",&fake_light()).is_err());
        assert_eq!(p.report.as_ref().unwrap().display,Some(d));
        assert_eq!(p.light.as_ref().unwrap().receipt().official(),Some(Official::D65));
        assert_eq!(frame(&ctx,&mut p,true,vec![]).0,None,"not automatic");
        let r=p.apply_rect.unwrap();
        assert_eq!(click(&ctx,&mut p,true,r).0,Some(d.rgb));
    }
}

