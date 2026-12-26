//! Explicit material-painting controls. No document mutation from selecting a
//! draft or opening this panel; native session admission and commit own it.
use egui::{ComboBox,Ui};
use procraft_core::{CanvasSession,tr,wet_material::{WetBristle,WetPigment,WetSettings}};
use crate::oil_curing_panel::SettingProposal;

#[derive(Default)]
pub(crate) struct WetMaterialPanel { draft:WetSettings, notice:Option<(String,bool)> }
impl WetMaterialPanel {
    pub(crate) fn show(&mut self,ui:&mut Ui,session:&CanvasSession,proposal:Option<SettingProposal>){
        ui.heading(tr("Wet Material"));
        ui.label(tr("Paint on a blank built-in sRGB layer with explicit finite virtual pigment and binder stock. Contact comes from the deformable bristle model, with exact mobile/fixed quantities. Virtual color projection uses three illustrative optical bands, not measured spectral paint."));
        ui.small(tr("Bounded first native edition: up to 1024 × 1024 pixels, compact strokes with a maximum 48-pixel nominal brush diameter, committed on pen lift. No selection or symmetry. Existing RGB layers are never retroactively reclassified."));
        if let Some(active)=session.wet_material_settings() {
            ui.strong(format!("{} · {} / {}",tr("Active"),active.material.label(),active.bristle.label()));
            ui.label(if active.continuous_contact{tr("Continuous contact active")}else{tr("Cached contact active")});
            if ui.button(tr("Use active settings as draft")).clicked(){self.draft=active;}
        }else{ui.weak(tr("Currently inactive"));}
        ui.separator();
        ui.horizontal_wrapped(|ui|{
            ui.label(tr("Pigment"));
            ComboBox::from_id_salt("wet pigment").selected_text(self.draft.material.label()).show_ui(ui,|ui|{
                for p in WetPigment::ALL{ui.selectable_value(&mut self.draft.material,p,p.label());}
            });
            ui.label(tr("Bristle"));
            ComboBox::from_id_salt("wet bristle").selected_text(self.draft.bristle.label()).show_ui(ui,|ui|{
                for b in WetBristle::ALL{ui.selectable_value(&mut self.draft.bristle,b,b.label());}
            });
        });
        ui.strong(tr("Finite brush charge"));
        ui.horizontal_wrapped(|ui|{
            for (name,load) in [("Pickup only",0),("Light",100_000),("Body",350_000),("Impasto",850_000)]{
                if ui.button(tr(name)).clicked(){self.draft.stroke_load=load;}
            }
        });
        ui.add(egui::Slider::new(&mut self.draft.stroke_load,0..=8_388_608).logarithmic(true).text(tr("Load (virtual units)")));
        ui.small(tr("Each stroke introduces only its named finite charge. Pickup and redeposit transfer exact quantities within the stroke; remaining stock is returned on lift. Set zero to move existing mobile paint without adding new pigment."));
        control(ui,&mut self.draft.binder_share,tr("Binder share"));
        ui.strong(tr("Transport and contact"));
        ui.checkbox(&mut self.draft.continuous_contact,tr("Continuous bristle contact"));
        ui.small(tr("Optional 24-bundle analytic footprint: fixed ferrule orientation with causal tilt and drag, instead of the cached tip bank. Actual pressure and finite stock are applied once."));
        control(ui,&mut self.draft.mobility,tr("Mobility"));
        control(ui,&mut self.draft.viscosity,tr("Viscosity"));
        control(ui,&mut self.draft.drag,tr("Directional drag"));
        control(ui,&mut self.draft.leveling,tr("Leveling"));
        control(ui,&mut self.draft.pickup,tr("Pickup"));
        control(ui,&mut self.draft.deposit,tr("Deposit"));
        ui.horizontal_wrapped(|ui|{
            if ui.button(tr("Activate / apply draft")).clicked(){
                let ok=session.set_wet_material_settings(Some(self.draft));
                self.notice=session.take_wet_material_notice().or_else(||Some((if ok{"Wet Material enabled"}else{"Material refused"}.into(),!ok)));
            }
            if ui.add_enabled(session.wet_material_settings().is_some(),egui::Button::new(tr("Exit Wet Material"))).clicked(){
                session.set_wet_material_settings(None);self.notice=session.take_wet_material_notice();
            }
            if ui.button(tr("Reset draft")).clicked(){self.draft=WetSettings::default();}
        });
        if let Some(r)=session.wet_material_receipt(){
            ui.separator();ui.strong(tr("Last committed material operation"));
            ui.label(format!("{}: {} | {}: {}",tr("Introduced"),r.introduced,tr("Returned"),r.returned));
            ui.label(format!("{}: {} | {}: {} | {}: {} | {}: {}",tr("Deposited"),r.deposited,tr("Picked up"),r.picked,tr("Moved"),r.moved,tr("Fixed"),r.fixed));
            ui.monospace(format!("Source: {:?}\nReturned: {:?}",r.source,r.returned_stock));
            if r.continuous_dabs>0{ui.label(format!("{}: {}",tr("Continuous settled dabs"),r.continuous_dabs));}
        }
        ui.separator();
        ui.strong(tr("Model-derived setting target"));
        if let Some(proposal)=proposal{
            let target=proposal.target_fixed_q16();
            ui.label(format!("{} {} · {:.2}% {}",tr("Prepared sample"),proposal.model_ticks(),100.*f64::from(target)/65535.,tr("absolute fixed fraction")));
            ui.small(tr("Applies this sample's proposed absolute target to existing material as one undoable edit, conserving pigment and binder. It cannot rewet already fixed material. This is not a chemical history of your painting."));
            if ui.button(tr("Apply model setting target to current material layer")).clicked(){
                let _=session.apply_wet_setting_target(target);self.notice=session.take_wet_material_notice();
            }
        }else{
            ui.weak(tr("Open Oil Curing, explicitly prepare a sample target, then return here. No automatic time progression."));
        }
        if let Some((said,warning))=&self.notice{
            if *warning{ui.colored_label(ui.visuals().warn_fg_color,said);}else{ui.label(said);}
        }
    }
}
fn control(ui:&mut Ui,n:&mut u16,label:&str){
    ui.add(egui::Slider::new(n,0..=1024).text(label));
}
