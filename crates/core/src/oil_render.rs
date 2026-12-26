//! Native Wet Material projection, version 1: exact virtual custody, approximated display.
//! The four original synthetic pigment families and a neutral transparent binder
//! have no measured pigment/paint identity. Three wavelength samples stand in for
//! artistic linear-RGB bands; this is NOT spectral tristimulus integration, calibrated
//! paint, spectral transmission through arbitrary backings, or physical gloss.
//! Raw transport amounts are never modified by projection.
use crate::oil_transport::{Cell, CELL_CAP};
use crate::paint_film_lab::Film as OpticalFilm;
use std::sync::OnceLock;

pub const MAX_CANVAS:usize=1024;
pub const MAX_MUTATION:usize=256;
pub const MATERIAL_IDS:[&str;5]=["warm-earth-v1","deep-blue-v1","lake-red-v1","pale-light-v1","binder-v1"];
const BINS:u32=32;
const DEPTH_STEP:u32=256; // 1/32 virtual unit (8192 volume quanta / unit)
const CACHE_SIZE:usize=8192;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Rect { pub x:usize,pub y:usize,pub w:usize,pub h:usize }
impl Rect {
    fn fits(self,size:[usize;2])->bool {
        self.w>0 && self.h>0 && self.x.checked_add(self.w).is_some_and(|x|x<=size[0])
            && self.y.checked_add(self.h).is_some_and(|y|y<=size[1])
    }
    fn halo(self,size:[usize;2])->Self {
        let x=self.x.saturating_sub(1);let y=self.y.saturating_sub(1);
        Self{x,y,w:(self.x+self.w+1).min(size[0])-x,h:(self.y+self.h+1).min(size[1])-y}
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Error { Extent,MissingCell,Optical,Receipt }
#[derive(Clone,Copy,Debug,Default)]
pub struct Work { pub output_pixels:u32,pub nonempty_pixels:u32,pub cache_hits:u32,pub evaluations:u32 }
#[derive(Debug)]
pub struct Region { pub rect:Rect,pub rgba:Vec<u8>,pub work:Work }
#[derive(Clone,Copy,Debug,Default)]
struct Body { r:[f64;3], opacity:f64 }
#[derive(Clone,Copy)]
struct Entry { key:u64, body:Body }

/// Reusable bounded cache; eviction affects work only, never the resulting
/// pixel. It holds no authority, no cell state or document identity.
pub struct Renderer { cache:Vec<Option<Entry>> }
impl Default for Renderer {
    fn default()->Self{Self{cache:vec![None;CACHE_SIZE]}}
}

fn coefficients()->Result<&'static [[(f64,f64);3];5],Error> {
    static COEFF:OnceLock<Option<[[(f64,f64);3];5]>>=OnceLock::new();
    COEFF.get_or_init(||{
        // Native wet slot order maps explicitly to existing shared synthetic
        // spectra. 610/550/460 nm are representative bands, not CIE functions.
        let mut profiles=[[(0.,0.);3];5];
        for (dst,src) in profiles.iter_mut().zip([1,0,3,2]) {
            let (_,c)=crate::pigment_mixture::authored_virtual_coefficients(src)?;
            for (band,nm) in dst.iter_mut().zip([610usize,550,460]) {
                let i=(nm-380)/5;
                *band=(*c.absorption().get(i)?,*c.scattering().get(i)?);
            }
        }
        Some(profiles)
    }).as_ref().ok_or(Error::Optical)
}
fn composition(cell:Cell)->[u8;5] {
    let mobile=cell.mobile().units();let fixed=cell.fixed().units();
    let volume=cell.height();
    if volume==0{return [0;5];}
    let mut bins=[0;5];let mut rem=[0;5];let mut assigned=0u32;
    for (((a,b),q),r) in mobile.into_iter().zip(fixed).zip(&mut bins).zip(&mut rem) {
        let n=(a+b)*BINS;*q=(n/volume) as u8;*r=n%volume;assigned+=u32::from(*q);
    }
    // Largest remainder, ties strictly lower stable material index.
    for _ in assigned..BINS {
        let Some((i,_))=rem.iter().enumerate().max_by_key(|(i,r)|(**r,std::cmp::Reverse(*i))) else{break;};
        if let (Some(q),Some(r))=(bins.get_mut(i),rem.get_mut(i)){*q+=1;*r=0;}
    }
    bins
}
fn solve(mix:[u8;5],depth:u32)->Result<Body,Error>{
    // depth zero is exactly transparent even pigment-rich.
    if depth==0{return Ok(Body::default());}
    let mut k=[0.;3];let mut s=[0.;3];
    for (q,profile) in mix.into_iter().zip(coefficients()?) {
        let f=f64::from(q)/f64::from(BINS);
        for ((k,s),(pk,ps)) in k.iter_mut().zip(&mut s).zip(profile) {
            *k+=f*pk;*s+=f*ps;
        }
    }
    let film=OpticalFilm{absorption:k,scattering:s,thickness:f64::from(depth)/32.,coverage:1.};
    let bands=film.bands().map_err(|_|Error::Optical)?;
    let r=bands.map(|b|b.reflectance);
    // The real display compositor accepts one alpha. Collapse three different
    // transmissions to a scalar approximation, not colored-light transport.
    let transmission=bands.iter().map(|b|b.transmittance).sum::<f64>()/3.;
    let opacity=(1.-transmission).max(r.into_iter().fold(0.,f64::max)).clamp(0.,1.);
    Ok(Body{r,opacity})
}
fn lerp(a:f64,b:f64,t:f64)->f64{a+(b-a)*t}
fn normalize(v:[f64;3])->[f64;3]{
    let length=v.iter().map(|x|x*x).sum::<f64>().sqrt();
    v.map(|x|x/length)
}
fn dot(a:[f64;3],b:[f64;3])->f64{a.into_iter().zip(b).map(|(a,b)|a*b).sum()}
fn encoded(v:f64)->f64{
    let v=v.clamp(0.,1.);
    if v<=0.0031308{12.92*v}else{1.055*v.powf(1./2.4)-0.055}
}
fn byte(v:f64)->u8{(v.clamp(0.,1.)*255.).round() as u8}

impl Renderer {
    fn cached(&mut self,mix:[u8;5],depth:u32,work:&mut Work)->Result<Body,Error>{
        if depth==0{return Ok(Body::default());}
        let key=mix.into_iter().fold(u64::from(depth),|key,q|(key<<6)|u64::from(q));
        // Stable integer avalanche; key equality always checked before reuse.
        let slot=((key.wrapping_mul(0x9e3779b97f4a7c15)>>32) as usize)&(CACHE_SIZE-1);
        let entry=self.cache.get_mut(slot).ok_or(Error::Optical)?;
        if let Some(e)=entry.as_ref().filter(|e|e.key==key){work.cache_hits+=1;return Ok(e.body);}
        let body=solve(mix,depth)?;work.evaluations+=1;
        *entry=Some(Entry{key,body});Ok(body)
    }
    fn pixel(&mut self,cell:Cell,near:[u32;4],work:&mut Work)->Result<[u8;4],Error>{
        let h=cell.height();
        if h==0{return Ok([0;4]);}
        if h>CELL_CAP{return Err(Error::Receipt);}
        work.nonempty_pixels+=1;
        let mix=composition(cell);
        let depth=h/DEPTH_STEP;let t=f64::from(h%DEPTH_STEP)/f64::from(DEPTH_STEP);
        let a=self.cached(mix,depth,work)?;
        let b=if t==0.{a}else{self.cached(mix,depth+1,work)?};
        let body=Body{r:std::array::from_fn(|i|{
            a.r.get(i).zip(b.r.get(i)).map_or(0.,|(a,b)|lerp(*a,*b,t))
        }),opacity:lerp(a.opacity,b.opacity,t)};
        let [left,right,up,down]=near;
        let normal=normalize([
            -2.*(f64::from(right)-f64::from(left))/8192.,
            -2.*(f64::from(down)-f64::from(up))/8192.,1.]);
        let light=normalize([-0.45,-0.35,1.]);
        let half=normalize([light.first().copied().unwrap_or(0.),light.get(1).copied().unwrap_or(0.),1.+light.last().copied().unwrap_or(1.)]);
        let shade=((0.5+0.5*dot(normal,light).max(0.))/(0.5+0.5*light.last().copied().unwrap_or(1.))).clamp(0.55,1.35);
        let mobile=f64::from(cell.mobile().volume())/f64::from(h);
        // No chemistry or external angle claim. Thickness makes a finite sheen,
        // wet mobility broadens and intensifies this fixed virtual light.
        let cover=(f64::from(h)/1024.).min(1.);
        let gloss=cover*((1.-mobile)*0.018*dot(normal,half).max(0.).powi(40)
            + mobile*0.14*dot(normal,half).max(0.).powi(10));
        let alpha=(body.opacity+(1.-body.opacity)*gloss).clamp(0.,1.);
        if alpha<=0.{return Ok([0;4]);}
        // Convert straight linear artistic color to encoded sRGB before
        // premultiplication, matching the actual native Rgba8Unorm layer owner.
        let [r,g,b]=body.r.map(|r|{
            let reflected=(r*shade).min(body.opacity)*(1.-gloss)+gloss;
            byte(encoded(reflected/alpha)*alpha)
        });
        Ok([r,g,b,byte(alpha)])
    }
    /// Render the precise changed box plus one output-lighting halo. The caller
    /// supplies actual complete post-transaction cells including the additional
    /// one-cell read halo. No missing unloaded/omitted cell becomes empty.
    /// Domain edges clamp to the actual edge, never to the ROI edge.
    pub fn region(&mut self,size:[usize;2],changed:Rect,mut cell:impl FnMut(usize,usize)->Option<Cell>)->Result<Region,Error>{
        let [w,h]=size;
        if w==0||h==0||w>MAX_CANVAS||h>MAX_CANVAS||changed.w>MAX_MUTATION||changed.h>MAX_MUTATION||!changed.fits(size){
            return Err(Error::Extent);
        }
        let rect=changed.halo(size);let read=rect.halo(size);
        let mut cells=Vec::with_capacity(read.w*read.h);
        for y in read.y..read.y+read.h {for x in read.x..read.x+read.w {
            cells.push(cell(x,y).ok_or(Error::MissingCell)?);
        }}
        let at=|x:usize,y:usize|cells.get((y-read.y)*read.w+(x-read.x)).copied().ok_or(Error::MissingCell);
        let mut rgba=Vec::with_capacity(rect.w*rect.h*4);let mut work=Work::default();
        for y in rect.y..rect.y+rect.h {for x in rect.x..rect.x+rect.w {
            let center=at(x,y)?;
            let near=[at(x.saturating_sub(1),y)?.height(),at((x+1).min(w-1),y)?.height(),
                at(x,y.saturating_sub(1))?.height(),at(x,(y+1).min(h-1))?.height()];
            rgba.extend(self.pixel(center,near,&mut work)?);work.output_pixels+=1;
        }}
        Ok(Region{rect,rgba,work})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_transport::Stock;
    fn c(mobile:[u32;5],fixed:[u32;5])->Cell {
        Cell::new(Stock::new(mobile).unwrap(),Stock::new(fixed).unwrap()).unwrap()
    }
    fn sample(r:&Region,x:usize,y:usize)->[u8;4] {
        let i=((y-r.rect.y)*r.rect.w+x-r.rect.x)*4;
        r.rgba[i..i+4].try_into().unwrap()
    }
    #[test]
    fn native_wet_renderer_identity_height_mobility_and_empty(){
        let empty=Cell::default();
        let warm=c([8192,0,0,0,0],[0;5]);
        let blue=c([0,8192,0,0,0],[0;5]);
        let lake=c([0,0,8192,0,0],[0;5]);
        let light=c([0,0,0,8192,0],[0;5]);
        let binder=c([0,0,0,0,8192],[0;5]);
        let fixed=c([0;5],[8192,0,0,0,0]);
        let mixed=c([4096,4096,0,0,0],[0;5]);
        let thin=c([512,0,0,0,0],[0;5]);
        assert_eq!(composition(mixed),[16,16,0,0,0]);
        let mut render=Renderer::default();
        let mut pixels=Vec::new();
        for cell in [empty,warm,blue,lake,light,binder,fixed,mixed,thin] {
            let r=render.region([5,5],Rect{x:2,y:2,w:1,h:1},|_,_|Some(cell)).unwrap();
            assert_eq!(r.rect,Rect{x:1,y:1,w:3,h:3});
            let p=sample(&r,2,2);
            assert!(p[..3].iter().all(|v|*v<=p[3]));
            pixels.push(p);
        }
        assert_eq!(pixels[0],[0;4]);
        // Independent scalar two-flux oracle, shared synthetic spectral
        // samples taken at 610/550/460 and no pixel readback as reference.
        let expected=[[0,0,0,0],[175,149,119,227],[112,130,171,226],
            [120,107,119,232],[219,219,217,223],[25,25,25,25],
            [165,133,93,224],[138,144,138,240],[42,41,38,53]];
        for (actual,wanted) in pixels.iter().zip(expected) {
            assert!(actual.iter().zip(wanted).all(|(a,b)|a.abs_diff(b)<=1),
                "synthetic display oracle {actual:?} vs {wanted:?}");
        }
        let distinct=pixels.iter().collect::<std::collections::HashSet<_>>();
        assert_eq!(distinct.len(),pixels.len(),"{pixels:?}");
        assert!(pixels[1][0]>pixels[1][2],"{pixels:?}");
        assert!(pixels[2][2]>pixels[2][0],"{pixels:?}");
        assert!(pixels[5][3]<pixels[1][3] && pixels[8][3]<pixels[1][3]);
    }
    #[test]
    fn native_wet_renderer_roi_halo_and_cache_exactness(){
        let size=[31,29];
        let cell=|x:usize,y:usize|{
            if x==0||y==0{return Some(Cell::default());}
            let h=2048+((x*3+y*7)%13) as u32*256;
            Some(c([h/2,0,h/4,0,h/4],[0;5]))
        };
        let mut a=Renderer::default();
        let full=a.region(size,Rect{x:0,y:0,w:31,h:29},cell).unwrap();
        let partial=a.region(size,Rect{x:7,y:8,w:10,h:9},cell).unwrap();
        assert_eq!(partial.rect,Rect{x:6,y:7,w:12,h:11});
        for y in 7..18 {for x in 6..18{assert_eq!(sample(&full,x,y),sample(&partial,x,y));}}
        assert!(partial.work.cache_hits>0);
        let cold=Renderer::default().region(size,Rect{x:7,y:8,w:10,h:9},cell).unwrap();
        assert_eq!(partial.rgba,cold.rgba);
        assert_eq!(a.region(size,Rect{x:7,y:8,w:10,h:9},|x,y|if(x,y)==(5,6){None}else{cell(x,y)}).unwrap_err(),Error::MissingCell);
        assert_eq!(a.region([1025,1],Rect{x:0,y:0,w:1,h:1},cell).unwrap_err(),Error::Extent);
        assert_eq!(a.region([1024,1024],Rect{x:0,y:0,w:257,h:1},cell).unwrap_err(),Error::Extent);
        // The same center actual film, asymmetric real neighbor heights.
        let center=c([0,0,0,8192,0],[0;5]);
        let low=Cell::default();let high=c([0,0,0,32768,0],[0;5]);
        let render=|flip| Renderer::default().region([5,5],Rect{x:2,y:2,w:1,h:1},|x,_|{
            Some(if x==2{center}else if (x<2)==flip{high}else{low})
        }).unwrap();
        assert_ne!(sample(&render(false),2,2),sample(&render(true),2,2));
    }
    #[test]
    fn native_wet_renderer_bounded_actual_palette_cost(){
        let uniform=c([2048,0,2048,0,2048],[0;5]);
        let mut renderer=Renderer::default();
        let region=renderer.region([1024,1024],Rect{x:200,y:300,w:256,h:256},|_,_|Some(uniform)).unwrap();
        assert_eq!(region.rect.w,258);assert_eq!(region.rect.h,258);
        assert_eq!(region.work.output_pixels,258*258);
        assert_eq!(region.work.evaluations,1);
        assert_eq!(region.work.cache_hits,258*258-1);
        assert_eq!(region.rgba.len(),258*258*4);
    }
}
