//! Explicit virtual contact from the native original Paper tile. Not
//! absorption, porosity, a pigment lookup or an optical color transform.
use procraft_gpu::CanvasPaper;
use crate::oil_transport::ONE;
use crate::oil_transport_planes::{Rect,RasterContact,Error};
const SIDE:usize=256;

pub(crate) struct PaperContact{
    paper:CanvasPaper,
    mips:Vec<Vec<u8>>,
    level:f64,
}
impl PaperContact{
    pub(crate) fn valid(p:&CanvasPaper)->bool{
        p.tile.len()==SIDE*SIDE && p.scale.is_finite() && (0.25..=16.).contains(&p.scale)
            && [p.strength,p.tooth].into_iter().all(|x|x.is_finite()&&(0.0..=1.).contains(&x))
    }
    pub(crate) fn new(p:&CanvasPaper)->Option<Self>{
        if !Self::valid(p){return None;}
        let mut mips=vec![p.tile.clone()];
        let mut n=SIDE;
        while n>1 {
            let prev=mips.last()?;
            let mut down=Vec::with_capacity(n*n/4);
            for y in (0..n).step_by(2){for x in (0..n).step_by(2){
                let i=y*n+x;
                let mut sum=0u32;for j in [i,i+1,i+n,i+n+1]{sum+=u32::from(*prev.get(j)?);}
                down.push(((sum+2)/4)as u8);
            }}
            mips.push(down);n/=2;
        }
        let level=(1./f64::from(p.scale)).log2().max(0.).min(8.);
        Some(Self{paper:p.clone(),mips,level})
    }
    /// The exact frozen source must still be current at the commit boundary.
    pub(crate) fn matches(&self,p:Option<&CanvasPaper>)->bool{p==Some(&self.paper)}
    fn sample(&self,level:usize,uv:[f64;2])->f64{
        let n=SIDE>>level;
        let [x,y]=uv.map(|u|u*n as f64-0.5);
        let [ix,iy]=[x.floor()as i64,y.floor()as i64];
        let [fx,fy]=[x-x.floor(),y-y.floor()];
        let at=|i:i64,j:i64|{
            let index=j.rem_euclid(n as i64) as usize*n+i.rem_euclid(n as i64)as usize;
            f64::from(self.mips.get(level).and_then(|m|m.get(index)).copied().unwrap_or(0))/255.
        };
        let lo=at(ix,iy)*(1.-fx)+at(ix+1,iy)*fx;
        let hi=at(ix,iy+1)*(1.-fx)+at(ix+1,iy+1)*fx;
        lo*(1.-fy)+hi*fy
    }
    pub(crate) fn gate(&self,x:u32,y:u32)->u16{
        let strength=f64::from(self.paper.strength);
        if strength==0.{return ONE;}
        let scale=f64::from(self.paper.scale)*SIDE as f64;
        let uv=[(f64::from(x)+0.5)/scale,(f64::from(y)+0.5)/scale];
        let a=self.level.floor()as usize;
        let b=(a+1).min(8);
        let t=self.level-a as f64;
        let h=self.sample(a,uv)*(1.-t)+self.sample(b,uv)*t;
        let soft=1.-strength*(1.-h);
        let u=((h-(strength-0.08))/0.08).clamp(0.,1.);
        let sharp=u*u*(3.-2.*u);
        let tooth=f64::from(self.paper.tooth);
        ((soft*(1.-tooth)+sharp*tooth)*f64::from(ONE)).round().clamp(0.,f64::from(ONE))as u16
    }
    pub(crate) fn apply(&self,rect:Rect,contact:&mut RasterContact)->Result<(),Error>{
        contact.modulate_touch(rect,|x,y|self.gate(x,y))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::oil_transport_planes::{self as p,Dab,Extent,Tip};
    use crate::oil_transport::Motion;
    fn paper(tile:Vec<u8>,scale:f32,strength:f32,tooth:f32)->CanvasPaper{
        CanvasPaper{tile,scale,strength,tooth,depth:0.,colour:None}
    }
    #[test]
    fn native_paper_contact_original_mips_periodic_coordinates_and_single_touch(){
        let tile=(0..SIDE*SIDE).map(|i|if i%SIDE<128{0}else{255}).collect::<Vec<_>>();
        let p=paper(tile.clone(),1.,1.,1.);
        let gate=PaperContact::new(&p).unwrap();
        assert_eq!(gate.mips.iter().map(Vec::len).sum::<usize>(),87381);
        assert_eq!(gate.mips.last().unwrap(),&[128]);
        assert_eq!((gate.gate(50,20),gate.gate(180,20)),(0,ONE));
        assert_eq!(gate.gate(180,20),gate.gate(436,276));
        assert!(gate.matches(Some(&p)));
        assert!(!gate.matches(Some(&paper(tile.clone(),0.5,1.,1.))));
        let repeat=PaperContact::new(&paper(tile.clone(),0.5,1.,1.)).unwrap();
        assert_eq!((repeat.gate(20,20),repeat.gate(90,20)),(0,ONE));
        assert_eq!(repeat.gate(90,20),repeat.gate(218,148));
        let unity=PaperContact::new(&paper(tile,0.75,0.,1.)).unwrap();
        let e=Extent::new(256,256).unwrap();
        let d=Dab{center:[128.,50.],radius:10.,roundness:1.,angle:0.,alpha:0.5,opacity:0.5,flip:[false;2]};
        let r=p::dab_roi(e,d).unwrap().unwrap();
        let tip=[255;64];let tip=Tip::new(8,&tip).unwrap();let mask=vec![true;r.pixels()];
        let old=p::raster_contact(e,r,d,tip,&mask,Motion::default()).unwrap();
        let mut no_change=old.clone();unity.apply(r,&mut no_change).unwrap();assert_eq!(no_change,old);
        let mut changed=old.clone();gate.apply(r,&mut changed).unwrap();
        let(x,y,w,_)=r.xywh();
        assert_eq!(changed.writable(),old.writable());
        for (i,(&before,&after)) in old.touch().iter().zip(changed.touch()).enumerate(){
            let g=gate.gate(x+i as u32%w,y+i as u32/w);
            assert_eq!(after,((u32::from(before)*u32::from(g)+u32::from(ONE)/2)/u32::from(ONE))as u16);
        }
        assert_ne!(changed.touch(),old.touch());
        assert!(PaperContact::new(&paper(vec![0;1],1.,1.,1.)).is_none());
    }
}
