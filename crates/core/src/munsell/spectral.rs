//! Explicit user-supplied sampled reflectance, illuminant and matching functions.
//! 380..780 nm at 5 nm common spacing, nonnegative passive object color only.
//! No data download, built-in measured samples, wavelength extrapolation,
//! RGB reconstruction, canvas action, pigment recipe or CCT→SPD inference.
//! Generic functions yield relative responses, not CIE color differences.
//! An original CIE observer is identified only by official metadata SHA256,
//! and then also validated as its full original table before extracting rows.

use std::{fs::File,io::Read,path::Path};
use sha2::{Digest,Sha256};
use super::measurement::{Method,Origin,Triple,xyz_lab};
use super::delta_e00;

pub const FIRST_NM:u16=380;
pub const LAST_NM:u16=780;
pub const STEP_NM:u16=5;
pub const N:usize=81;
pub const MAX_BYTES:usize=128*1024;
pub fn wavelengths()->[u16;N]{std::array::from_fn(|i|FIRST_NM+i as u16*STEP_NM)}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Role {Reflectance,Illuminant,Observer}
impl Role{
    pub fn label(self)->&'static str{match self{Self::Reflectance=>"Reflectance",Self::Illuminant=>"Relative illuminant SPD",Self::Observer=>"Matching functions"}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Official {Cie1931,Cie1964,A,D50,D65,C}
impl Official{
    pub const ALL:[Self;6]=[Self::Cie1931,Self::Cie1964,Self::A,Self::D50,Self::D65,Self::C];
    pub fn label(self)->&'static str{match self{
        Self::Cie1931=>"CIE 1931 2° standard colorimetric observer",
        Self::Cie1964=>"CIE 1964 10° standard colorimetric observer",
        Self::A=>"CIE standard illuminant A",Self::D50=>"CIE standard illuminant D50",
        Self::D65=>"CIE standard illuminant D65",Self::C=>"CIE illuminant C (historical)",
    }}
    pub fn doi(self)->&'static str{match self{
        Self::Cie1931=>"10.25039/CIE.DS.xvudnb9b",Self::Cie1964=>"10.25039/CIE.DS.sqksu2n5",
        Self::A=>"10.25039/CIE.DS.8jsxjrsn",Self::D50=>"10.25039/CIE.DS.etgmuqt5",
        Self::D65=>"10.25039/CIE.DS.hjfjmt59",Self::C=>"10.25039/CIE.DS.mjdd2enu",
    }}
    pub fn sha256(self)->&'static str{match self{
        Self::Cie1931=>"fa663e3535a7e0763a745993a1f0a192eb0275ac46ad2d1befd7626841e713c1",
        Self::Cie1964=>"1b27fd4e8ca1167b47c3a6aee3aafe56abc57eae51fa20032cb83704224a27dc",
        Self::A=>"61ef23fe146b8b665c74706717ab28cec7db6c9022993490bdc71991f43cb59b",
        Self::D50=>"b23049c6f7b266c1c1fbe147aa271e8930ca02d6e569c5ae1804c036faea4193",
        Self::D65=>"e76f210bffff3d552ef7113025da5f325d5dfec200dd4b878b1a2f3a507032cb",
        Self::C=>"51c53bf065345fc1fb9d50aff40fb0a2ce370bcf35121a3dc4bafc0888602f0b",
    }}
    fn role(self)->Role{match self{Self::Cie1931|Self::Cie1964=>Role::Observer,_=>Role::Illuminant}}
    fn grids(self)->&'static [[u16;3]]{match self{
        Self::Cie1931|Self::Cie1964=>&[[360,830,1]],
        Self::A|Self::D50=>&[[300,830,1]],
        // Official metadata description/column-bound discrepancies are
        // handled only after exact byte identity. Report the actual admitted
        // original grid. A different, unrecognized revision cannot use this.
        Self::D65=>&[[300,830,1],[360,830,1]],
        Self::C=>&[[300,780,5],[380,780,5]],
    }}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Unit {Fraction,Percent,RelativeSpd,MatchingFunction}
impl Unit{pub fn label(self)->&'static str{match self{
    Self::Fraction=>"reflectance fraction",Self::Percent=>"reflectance percent (normalized once)",
    Self::RelativeSpd=>"relative SPD",Self::MatchingFunction=>"three matching functions",
}}}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Receipt{
    name:String,sha:String,role:Role,unit:Unit,grid:[u16;3],official:Option<Official>,
}
impl Receipt{
    pub fn name(&self)->&str{&self.name}
    pub fn sha256(&self)->&str{&self.sha}
    pub fn role(&self)->Role{self.role}
    pub fn unit(&self)->Unit{self.unit}
    pub fn original_grid(&self)->[u16;3]{self.grid}
    pub fn official(&self)->Option<Official>{self.official}
    pub fn description(&self)->String{
        let verified=self.official.map_or("User-supplied numerical table; not an independently verified CIE standard".into(),|s|format!("Exact official CIE source bytes by metadata SHA256: {}; DOI {}; CC BY-SA 4.0",s.label(),s.doi()));
        format!("{} — {}\n{}\n{}; original grid {}..{} nm / {} nm; calculation grid {}..{} nm / {} nm\nSHA256 {}",
            self.name,self.role.label(),verified,self.unit.label(),self.grid[0],self.grid[1],self.grid[2],FIRST_NM,LAST_NM,STEP_NM,self.sha)
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Error {File, Oversize, Encoding, Header, WrongRole, Label, Grid, Numeric, Scope, IncompleteMethod, Method, Origin, Normalization}
impl Error{pub fn message(self)->&'static str{match self{
    Self::File=>"Choose a readable regular local CSV file.",
    Self::Oversize=>"CSV exceeds the 128 KiB bounded import.",
    Self::Encoding=>"Expected plain UTF-8 numeric CSV, not binary/spreadsheet/quoted metadata.",
    Self::Header=>"Use the exact declared column header and numeric values, or an exact hash-verified original official CIE CSV.",
    Self::WrongRole=>"The official hash or declared columns identify a different table role.",
    Self::Label=>"Enter a bounded nonempty source label without control characters.",
    Self::Grid=>"Expected complete ascending wavelength grid with exact 5 nm user samples (380–780), or the proven full original official grid. No gaps, duplicates or interpolation.",
    Self::Numeric=>"Values must be finite, nonnegative, in the declared bounded units. No missing data or arbitrary NaN/negative matching coefficients.",
    Self::Scope=>"Confirm opaque passive nonfluorescent, non-emissive scalar reflectance under the declared measurement setup.",
    Self::IncompleteMethod=>"Reflectance pair needs both declared geometry, backing, UV and a specific shared setup ID.",
    Self::Method=>"Reflectance A/B measurement protocols differ; no implicit physical comparability.",
    Self::Origin=>"Keep user-declared measured values and user-authored synthetic spectra separate.",
    Self::Normalization=>"No adequate positive overlap with the second matching function, or condition exceeded bounded numerical normalization range.",
}}}
fn hash(bytes:&[u8])->String{format!("{:x}",Sha256::digest(bytes))}
pub fn read_file(path:&Path)->Result<Vec<u8>,Error>{
    let initial=std::fs::metadata(path).map_err(|_|Error::File)?;
    if !initial.is_file(){return Err(Error::File)}
    if initial.len()>MAX_BYTES as u64{return Err(Error::Oversize)}
    // Use existing safe rustix Unix owner with NONBLOCK so a substituted
    // FIFO cannot block between metadata and open. Verify the acquired fd.
    #[cfg(unix)]
    let f=File::from(rustix::fs::open(path,rustix::fs::OFlags::RDONLY|rustix::fs::OFlags::NONBLOCK|rustix::fs::OFlags::CLOEXEC,rustix::fs::Mode::empty()).map_err(|_|Error::File)?);
    #[cfg(not(unix))]
    let f=File::open(path).map_err(|_|Error::File)?;
    let m=f.metadata().map_err(|_|Error::File)?;
    if !m.is_file(){return Err(Error::File)}
    if m.len()>MAX_BYTES as u64{return Err(Error::Oversize)}
    let mut b=Vec::with_capacity(m.len() as usize);
    f.take(MAX_BYTES as u64+1).read_to_end(&mut b).map_err(|_|Error::File)?;
    if b.len()>MAX_BYTES{return Err(Error::Oversize)}
    Ok(b)
}
fn label(s:&str)->Result<String,Error>{
    if s.chars().any(char::is_control){return Err(Error::Label)}
    let s=s.trim();
    if s.is_empty()||s.len()>256||s.chars().count()>64{return Err(Error::Label)}
    Ok(s.to_owned())
}
type Row=(u16,Triple);
struct Table{receipt:Receipt,values:[Triple;N]}
fn parse(name:&str,bytes:&[u8],role:Role)->Result<Table,Error>{
    let name=label(name)?;
    if bytes.len()>MAX_BYTES{return Err(Error::Oversize)}
    let text=std::str::from_utf8(bytes).map_err(|_|Error::Encoding)?;
    let sha=hash(bytes);
    let official=Official::ALL.into_iter().find(|o|o.sha256()==sha);
    let mut lines=text.lines();
    let unit=if let Some(o)=official{
        if o.role()!=role{return Err(Error::WrongRole)}
        if role==Role::Observer{Unit::MatchingFunction}else{Unit::RelativeSpd}
    }else{
        let h=lines.next().ok_or(Error::Header)?;
        let (r,u)=match h {
            "wavelength_nm,reflectance_fraction"=>(Role::Reflectance,Unit::Fraction),
            "wavelength_nm,reflectance_percent"=>(Role::Reflectance,Unit::Percent),
            "wavelength_nm,relative_spd"=>(Role::Illuminant,Unit::RelativeSpd),
            "wavelength_nm,x_bar,y_bar,z_bar"=>(Role::Observer,Unit::MatchingFunction),
            _=>return Err(Error::Header),
        };
        if r!=role{return Err(Error::WrongRole)}
        u
    };
    let columns=if role==Role::Observer{3}else{1};
    let mut rows=Vec::<Row>::with_capacity(if official.is_some(){531}else{N});
    for line in lines{
        if line.len()>384||rows.len()>=600{return Err(Error::Grid)}
        let mut cells=line.split(',');
        let nm=cells.next().and_then(|v|v.trim().parse::<u16>().ok()).ok_or(Error::Grid)?;
        let mut v=[0.0;3];
        for j in 0..columns{
            let cell=cells.next().ok_or(Error::Header)?.trim();
            // Metadata explicitly gives 1964 z_bar last 559 nm (NaN beyond
            // it e.g. 579). Only exact official bytes are eligible for this
            // documented zero outside function support, never user spectra.
            let absent_tail=official==Some(Official::Cie1964)&&j==2&&nm>=560;
            let x=if absent_tail&&cell=="NaN"{0.0}else{
                cell.parse::<f64>().map_err(|_|Error::Numeric)?
            };
            let bound=match unit{Unit::Fraction=>1.0,Unit::Percent=>100.0,Unit::RelativeSpd=>1e12,Unit::MatchingFunction=>1e6};
            if !x.is_finite()||!(0.0..=bound).contains(&x)||(absent_tail&&x!=0.0){return Err(Error::Numeric)}
            v[j]=if unit==Unit::Percent{x/100.0}else{x};
        }
        if cells.next().is_some(){return Err(Error::Header)}
        rows.push((nm,v));
    }
    let first=rows.first().ok_or(Error::Grid)?.0;
    let last=rows.last().ok_or(Error::Grid)?.0;
    let step=rows.get(1).and_then(|r|r.0.checked_sub(first)).filter(|&v|v>0).ok_or(Error::Grid)?;
    let grid=[first,last,step];
    if let Some(o)=official {
        if !o.grids().contains(&grid){return Err(Error::Grid)}
    } else if grid!=[FIRST_NM,LAST_NM,STEP_NM]{return Err(Error::Grid)}
    if rows.len()!=usize::from(last.checked_sub(first).ok_or(Error::Grid)?/step)+1 ||
        rows.iter().enumerate().any(|(i,(nm,_))|usize::from(*nm)!=usize::from(first)+i*usize::from(step)){
        return Err(Error::Grid)
    }
    let mut values=[[0.0;3];N];
    for (i,nm) in wavelengths().into_iter().enumerate(){
        let offset=nm.checked_sub(first).ok_or(Error::Grid)?;
        if offset%step!=0{return Err(Error::Grid)}
        let (actual,v)=*rows.get(usize::from(offset/step)).ok_or(Error::Grid)?;
        if actual!=nm{return Err(Error::Grid)}
        values[i]=v;
    }
    if role!=Role::Reflectance{
        // Each admitted function/illuminant needs some positive sample
        // on the actual computation grid. No inferred missing weights.
        if (0..columns).any(|j|!values.iter().any(|v|v[j]>0.0)){return Err(Error::Numeric)}
    }
    Ok(Table{receipt:Receipt{name,sha,role,unit,grid,official},values})
}

#[derive(Clone,Debug,PartialEq)]
pub struct Reflectance{receipt:Receipt,values:[f64;N],method:Method,origin:Origin}
impl Reflectance{
    pub fn from_csv(name:&str,bytes:&[u8],method:Method,origin:Origin,confirmed:bool)->Result<Self,Error>{
        if !confirmed{return Err(Error::Scope)}
        let p=parse(name,bytes,Role::Reflectance)?;
        Ok(Self{receipt:p.receipt,values:p.values.map(|v|v[0]),method,origin})
    }
    pub fn receipt(&self)->&Receipt{&self.receipt}
    pub fn values(&self)->&[f64;N]{&self.values}
    pub fn method(&self)->&Method{&self.method}
    pub fn origin(&self)->Origin{self.origin}
    pub fn description(&self)->String{format!("{}\n{}\n{}",self.receipt.description(),self.origin.label(),self.method.description())}
}
#[derive(Clone,Debug,PartialEq)]
pub struct Illuminant{receipt:Receipt,values:[f64;N]}
impl Illuminant{
    pub fn from_csv(name:&str,bytes:&[u8])->Result<Self,Error>{
        let p=parse(name,bytes,Role::Illuminant)?;
        Ok(Self{receipt:p.receipt,values:p.values.map(|v|v[0])})
    }
    pub fn receipt(&self)->&Receipt{&self.receipt}
    pub fn values(&self)->&[f64;N]{&self.values}
}
#[derive(Clone,Debug,PartialEq)]
pub struct Observer{receipt:Receipt,values:[Triple;N]}
impl Observer{
    pub fn from_csv(name:&str,bytes:&[u8])->Result<Self,Error>{
        let p=parse(name,bytes,Role::Observer)?;
        Ok(Self{receipt:p.receipt,values:p.values})
    }
    pub fn receipt(&self)->&Receipt{&self.receipt}
    pub fn values(&self)->&[Triple;N]{&self.values}
    pub fn verified_cie(&self)->Option<Official>{self.receipt.official.filter(|o|matches!(o,Official::Cie1931|Official::Cie1964))}
}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct CieDifference{pub a_lab:Triple,pub b_lab:Triple,pub de00:f64,pub de76:f64}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct PairResult{
    pub white:Triple,pub a:Triple,pub b:Triple,pub delta:Triple,
    pub response_l2:f64,pub max_reflectance_delta:f64,pub rms_reflectance_delta:f64,
    pub cie:Option<CieDifference>,
}
impl PairResult{
    pub fn description(self)->String{
        let xyz=|v:Triple|format!("{:.9}, {:.9}, {:.9}",v[0],v[1],v[2]);
        let mut out=format!("Normalized three-channel white: {}\nA: {}\nB: {}\nB−A: {}\nResponse L2 {:.9} (not a perceptual metric)\nReflectance max absolute difference {:.9}, RMS {:.9} (fractions)",
            xyz(self.white),xyz(self.a),xyz(self.b),xyz(self.delta),self.response_l2,self.max_reflectance_delta,self.rms_reflectance_delta);
        if let Some(c)=self.cie{
            out.push_str(&format!("\nHash-verified CIE observer, sampled XYZ and common-white Lab: A {}; B {}; ΔE00 {:.6}, ΔE76 {:.6} (rounded numerical values, no universal perceptual tolerance)",xyz(c.a_lab),xyz(c.b_lab),c.de00,c.de76));
        }else{
            out.push_str("\nNo standardized CIE Lab or ΔE00: observer not hash-verified CIE, or white unsuitable. Relative responses alone do not imply perceptual distance.");
        }
        out
    }
}
pub fn compare_pair(a:&Reflectance,b:&Reflectance,light:&Illuminant,observer:&Observer)->Result<PairResult,Error>{
    if a.origin!=b.origin{return Err(Error::Origin)}
    if !a.method.complete()||!b.method.complete(){return Err(Error::IncompleteMethod)}
    if a.method!=b.method{return Err(Error::Method)}
    // Renormalize positive relative SPD and all observer channels by common
    // maxima only to keep arithmetic bounded. Both global scales cancel in k.
    // Equal 5 nm grid spacing also cancels in the perfect-diffuser normalization.
    let lmax=light.values.iter().copied().fold(0.0_f64,f64::max);
    let cmax=observer.values.iter().flatten().copied().fold(0.0_f64,f64::max);
    if !(lmax>0.0&&cmax>0.0){return Err(Error::Normalization)}
    let mut w=[0.0;3];let mut ra=[0.0;3];let mut rb=[0.0;3];
    let mut max_delta=0.0_f64;let mut sum_sq=0.0;
    for i in 0..N{
        let s=light.values[i]/lmax;
        for j in 0..3{
            let weight=s*(observer.values[i][j]/cmax);
            w[j]+=weight;ra[j]+=weight*a.values[i];rb[j]+=weight*b.values[i];
        }
        let d=a.values[i]-b.values[i];max_delta=max_delta.max(d.abs());sum_sq+=d*d;
    }
    if !w[1].is_finite()||w[1]<1e-12{return Err(Error::Normalization)}
    let k=100.0/w[1];
    let mut white=w.map(|n|n*k);white[1]=100.0;
    let a=ra.map(|n|n*k);let b=rb.map(|n|n*k);
    if !white.into_iter().chain(a).chain(b).all(|n|n.is_finite()&&(0.0..=1e9).contains(&n)){return Err(Error::Normalization)}
    let delta=std::array::from_fn(|i|b[i]-a[i]);
    let l2=delta[0].hypot(delta[1].hypot(delta[2]));
    let cie=if observer.verified_cie().is_some()&&white.iter().all(|v|*v>1e-9){
        let (a_lab,b_lab)=(xyz_lab(a,white),xyz_lab(b,white));
        let de00=delta_e00(a_lab,b_lab);
        let de76=(a_lab[0]-b_lab[0]).hypot((a_lab[1]-b_lab[1]).hypot(a_lab[2]-b_lab[2]));
        if !de00.is_finite()||!de76.is_finite(){return Err(Error::Normalization)}
        Some(CieDifference{a_lab,b_lab,de00,de76})
    }else{None};
    Ok(PairResult{white,a,b,delta,response_l2:l2,max_reflectance_delta:max_delta,
        rms_reflectance_delta:(sum_sq/N as f64).sqrt(),cie})
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::measurement::{Geometry,Backing,Uv};
    fn scalar(header:&str,values:[f64;N])->Vec<u8>{
        let mut t=format!("{header}\n");
        for (nm,v) in wavelengths().into_iter().zip(values){t.push_str(&format!("{nm},{v}\n"))}
        t.into_bytes()
    }
    fn functions(values:[Triple;N])->Vec<u8>{
        let mut t="wavelength_nm,x_bar,y_bar,z_bar\n".to_string();
        for (nm,[a,b,c]) in wavelengths().into_iter().zip(values){t.push_str(&format!("{nm},{a},{b},{c}\n"))}
        t.into_bytes()
    }
    fn method()->Method{Method::new(Geometry::FortyFive0,Backing::Opaque,Uv::Controlled,"synthetic numerical protocol, not instrument").unwrap()}
    fn rho(values:[f64;N])->Reflectance{
        Reflectance::from_csv("Original numerical fixture",&scalar("wavelength_nm,reflectance_fraction",values),method(),Origin::Synthetic,true).unwrap()
    }
    fn close(v:Triple,w:Triple){for (a,b) in v.into_iter().zip(w){assert!((a-b).abs()<1e-12,"{a} vs {b}");}}
    fn toy()->Observer{
        // Original mathematical fixture, NOT a standard or actual human
        // observer. 4 bins have independently authored 3-channel weights.
        let mut f=[[0.0;3];N];
        f[0]=[1.0,0.0,0.0];f[1]=[0.0,1.0,0.0];f[2]=[0.0,0.0,1.0];f[3]=[1.0;3];
        Observer::from_csv("Three-channel synthetic fixture",&functions(f)).unwrap()
    }
    fn lamp(v:[f64;N])->Illuminant{Illuminant::from_csv("Synthetic relative weights",&scalar("wavelength_nm,relative_spd",v)).unwrap()}
    #[test]
    fn spectral_pair_original_nullspace_pair_real_alternate_weights_diff_and_scale() {
        let mut rb=[0.5;N];rb[0]=0.75;rb[1]=0.75;rb[2]=0.75;rb[3]=0.25;
        let a=rho([0.5;N]);let b=rho(rb);
        assert_ne!(a.values(),b.values());
        let f=toy();let l=lamp([1.0;N]);
        let p=compare_pair(&a,&b,&l,&f).unwrap();
        // On this explicit mathematical system R_B−R_A=(1,1,1,−1)/4
        // is in the reference nullspace, NOT proof of physical pigments.
        close(p.white,[100.0;3]);close(p.a,[50.0;3]);close(p.b,[50.0;3]);
        close(p.delta,[0.0;3]);assert_eq!(p.response_l2,0.0);
        assert_eq!(p.max_reflectance_delta,0.25);
        assert!((p.rms_reflectance_delta-1.0/18.0).abs()<1e-12);
        assert!(p.cie.is_none()&&p.description().contains("No standardized CIE Lab"));
        // Alternate SPD alone increases the common lobe weight. Same two
        // exact unchanged spectra, reference observer retained.
        let mut s=[1.0;N];s[3]=2.0;
        let alt=lamp(s);
        let q=compare_pair(&a,&b,&alt,&f).unwrap();
        close(q.white,[100.0;3]);close(q.a,[50.0;3]);close(q.b,[125.0/3.0;3]);
        close(q.delta,[-25.0/3.0;3]);assert!((q.response_l2-(25.0/3.0)*3.0_f64.sqrt()).abs()<1e-12);
        let scaled=lamp(s.map(|v|v*7.0));
        let same=compare_pair(&a,&b,&scaled,&f).unwrap();close(q.a,same.a);close(q.b,same.b);
        // Observer only, reference illumination unchanged, change one lobe.
        let mut f2=*f.values();f2[3][0]=2.0;
        let changed=Observer::from_csv("Second synthetic weighting",&functions(f2)).unwrap();
        let q=compare_pair(&a,&b,&l,&changed).unwrap();
        close(q.white,[150.0,100.0,100.0]);close(q.a,[75.0,50.0,50.0]);close(q.b,[62.5,50.0,50.0]);
        assert_eq!(q.delta,[-12.5,0.0,0.0]);
        assert!(q.cie.is_none());
        let same=compare_pair(&a,&b,&l,&f).unwrap();assert_eq!(same,p);
        let identical=compare_pair(&b,&b,&alt,&changed).unwrap();
        assert_eq!(identical.response_l2,0.0);assert_eq!(identical.rms_reflectance_delta,0.0);
        // Relative perfect diffuser endpoints and flat neutral scaling.
        close(compare_pair(&rho([0.0;N]),&rho([1.0;N]),&l,&f).unwrap().b,[100.0;3]);
        close(compare_pair(&rho([0.0;N]),&rho([1.0;N]),&alt,&changed).unwrap().a,[0.0;3]);
        let neutral=compare_pair(&rho([0.25;N]),&rho([1.0;N]),&alt,&changed).unwrap();
        close(neutral.a,neutral.white.map(|v|v*0.25));close(neutral.b,neutral.white);
        // SPD positive only where toy second channel is zero: fail closed.
        let mut bad=[0.0;N];bad[0]=1.0;
        assert_eq!(compare_pair(&a,&b,&lamp(bad),&f),Err(Error::Normalization));
    }

    #[test]
    fn spectral_pair_strict_roles_units_original_grid_and_user_claim_not_verified_cie(){
        let fraction=scalar("wavelength_nm,reflectance_fraction",[0.25;N]);
        let percent=scalar("wavelength_nm,reflectance_percent",[25.0;N]);
        let a=Reflectance::from_csv("A fraction",&fraction,method(),Origin::Synthetic,true).unwrap();
        let b=Reflectance::from_csv("A percentage",&percent,method(),Origin::Synthetic,true).unwrap();
        assert_eq!(a.values(),b.values());assert_ne!(a.receipt().sha256(),b.receipt().sha256());
        assert_eq!(a.receipt().sha256(),hash(&fraction));assert_eq!(b.receipt().unit(),Unit::Percent);
        assert_eq!(a.receipt().original_grid(),[380,780,5]);
        assert_eq!(compare_pair(&a,&b,&lamp([1.0;N]),&toy()).unwrap().response_l2,0.0);
        assert_eq!(Illuminant::from_csv("Wrong role",&fraction),Err(Error::WrongRole));
        assert_eq!(Observer::from_csv("Wrong role",&fraction),Err(Error::WrongRole));
        assert_eq!(Reflectance::from_csv("Not confirmed",&fraction,method(),Origin::Synthetic,false),Err(Error::Scope));
        for text in [
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25","380,0.25"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25\n",""),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25","386,0.25"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25","385,NaN"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25","385,-0.01"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25","385,1.01"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25","385,0.25,8"),
            String::from_utf8(fraction.clone()).unwrap().replace("reflectance_fraction","R"),
        ]{assert!(Reflectance::from_csv("Malformed",text.as_bytes(),method(),Origin::Synthetic,true).is_err());}
        assert_eq!(Observer::from_csv("Bad UTF8",&[0xff]),Err(Error::Encoding));
        assert_eq!(Illuminant::from_csv("Huge",&vec![b'x';MAX_BYTES+1]),Err(Error::Oversize));
        assert!(Illuminant::from_csv("Zero",&scalar("wavelength_nm,relative_spd",[0.0;N])).is_err());
        let mut f=*toy().values();f[3][0]=-1.0;
        assert!(Observer::from_csv("negative",&functions(f)).is_err());
        // Names, even a full official name, cannot turn arbitrary functions
        // into the true CIE standard or enable standardized Lab differences.
        let claimed=Observer::from_csv(Official::Cie1931.label(),&functions(*toy().values())).unwrap();
        assert!(claimed.verified_cie().is_none()&&claimed.receipt().description().contains("not an independently verified CIE"));
        assert!(compare_pair(&a,&b,&lamp([1.0;N]),&claimed).unwrap().cie.is_none());
        let mut raw=String::from_utf8(functions(*toy().values())).unwrap();
        raw=raw.replace("wavelength_nm,x_bar,y_bar,z_bar\n","");
        assert_eq!(Observer::from_csv("Unverified headerless original claim",raw.as_bytes()),Err(Error::Header));
        let official=Official::ALL;
        assert_eq!(official.len(),6);assert!(official.iter().all(|o|o.sha256().len()==64));
        for (i,o) in official.iter().enumerate(){assert!(!official[..i].iter().any(|p|p.sha256()==o.sha256()));}
    }
    #[test]
    fn spectral_pair_incomplete_method_mismatch_origin_and_actual_bounded_regular_file(){
        let bytes=scalar("wavelength_nm,reflectance_fraction",[0.5;N]);
        let a=rho([0.5;N]);let f=toy();let l=lamp([1.0;N]);
        let other=Reflectance::from_csv("B other scope",&bytes,method(),Origin::Declared,true).unwrap();
        assert_eq!(compare_pair(&a,&other,&l,&f),Err(Error::Origin));
        let make=|m|Reflectance::from_csv("B",&bytes,m,Origin::Synthetic,true).unwrap();
        let b=make(Method::new(Geometry::Unknown,Backing::Opaque,Uv::Controlled,method().setup()).unwrap());
        assert_eq!(compare_pair(&a,&b,&l,&f),Err(Error::IncompleteMethod));
        let b=make(Method::new(Geometry::FortyFive0,Backing::Black,Uv::Controlled,method().setup()).unwrap());
        assert_eq!(compare_pair(&a,&b,&l,&f),Err(Error::Method));
        let tick=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("procraft-spectral-{}-{tick}",std::process::id()));
        std::fs::create_dir(&dir).unwrap();let file=dir.join("input.csv");
        std::fs::write(&file,&bytes).unwrap();
        let read=read_file(&file).unwrap();assert_eq!(read,bytes);
        assert_eq!(read_file(&dir),Err(Error::File));
        std::fs::write(&file,vec![0u8;MAX_BYTES+1]).unwrap();
        assert_eq!(read_file(&file),Err(Error::Oversize));
        let _=std::fs::remove_dir_all(dir);
    }
}
