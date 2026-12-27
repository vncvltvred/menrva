#!/usr/bin/env python3
"""Counterpoint in Oxide. Original deterministic nonrepresentational study.

Code-authored transparent raster layers, not a photograph, UI mockup, or
claim of native oil simulation. Source palette inspired by supplied Menrva
application icon. Requires NumPy + Pillow (no remote assets or downloads).
"""
from pathlib import Path
import argparse, io, json, hashlib, zipfile, xml.etree.ElementTree as ET
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

W,H=960,640
R=2
SEED=620315
rng=np.random.default_rng(SEED)
yy,xx=np.indices((H,W), dtype=np.float32)
X=xx/W; Y=yy/H
def rgb(s): return np.array([int(s[i:i+2],16) for i in (0,2,4)],np.float32)
def noise(w,h):
    a=rng.uniform(0,255,(h,w)).astype(np.uint8)
    return np.array(Image.fromarray(a).resize((W,H),Image.Resampling.BICUBIC),np.float32)/127.5-1
n1,n2,n3,n4=noise(8,6),noise(27,21),noise(105,74),noise(252,171)
gr=rng.normal(0,1,(H,W)).astype(np.float32)
def tex(base, target, amount, dx=1.,dy=.8):
    m=np.clip(amount,0,1)
    a=rgb(base); b=rgb(target)
    if np.ndim(m)==0:m=np.full((H,W),m,np.float32)
    result=a[None,None,:]*(1-m[:,:,None])+b[None,None,:]*m[:,:,None]
    grain=3.15*n4+2.2*gr + 1.35*np.sin(xx*1.91)*np.sin(yy*2.03)
    result+=grain[:,:,None]*np.array([dx,dy,.8],np.float32)
    return np.uint8(np.clip(result,0,255)+.5)
def make_rgba(color,alpha):
    if np.ndim(alpha)==0:alpha=np.full((H,W),alpha,np.float32)
    a=np.zeros((H,W,4),np.uint8)
    a[:,:,:3]=color
    a[:,:,3]=np.uint8(np.clip(alpha,0,255)+.5)
    a[a[:,:,3]==0,:3]=0
    return Image.fromarray(a,'RGBA')
def empty():return Image.new('RGBA',(W,H))
def poly_mask(points, jitter=1.5, spacing=8, blur=.35):
    out=[]
    for p,q in zip(points,points[1:]+points[:1]):
        p=np.array(p,np.float64);q=np.array(q,np.float64)
        delta=q-p;dist=float(np.linalg.norm(delta));count=max(2,int(dist/spacing))
        normal=np.array([-delta[1],delta[0]])/(dist or 1)
        for i in range(count):
            t=i/count;offset=(rng.normal(0,jitter*.40) if i else 0)
            pos=p+t*delta+normal*offset
            out.append(tuple(pos*R))
    im=Image.new('L',(W*R,H*R));ImageDraw.Draw(im).polygon(out,fill=255)
    if blur:im=im.filter(ImageFilter.GaussianBlur(blur*R))
    return np.array(im.resize((W,H),Image.Resampling.LANCZOS),np.float32)/255.
def paint(layer,pts,base,target,mix,jitter=2.,opacity=1.,erosion=.03,blur=.35):
    mask=poly_mask(pts,jitter,blur=blur)
    # Sparse translucencies and exposed underpaint; retain visibly different
    # edge types. The textured interior and edge scrape share no UI effect.
    rim=np.maximum(0,mask-np.asarray(Image.fromarray(np.uint8(mask*255)).filter(ImageFilter.GaussianBlur(2.0)),np.float32)/255)
    worn=np.clip(-n3-.45*n4+.35*gr,0,1.)
    mask*= (1-erosion*worn)
    mask*=255*opacity
    col=tex(base,target,mix+.13*n2+.08*n3+rim*(.64+.28*n4))
    layer.alpha_composite(make_rgba(col,mask))
def knife_marks(layer,poly,count,base,target,angle,lengths,widths,opacity, seed_texture=True):
    """Small discontinuous dry marks. Clip each to actual authored region."""
    clip=poly_mask(poly,0,spacing=20,blur=.0)
    im=Image.new('RGBA',(W*R,H*R))
    d=ImageDraw.Draw(im)
    ys,xs=np.where(clip>.99)
    if len(xs)==0:return
    base=rgb(base);target=rgb(target); 
    for i in range(count):
        j=int(rng.integers(0,len(xs)));x=float(xs[j]);y=float(ys[j])
        l=float(rng.uniform(*lengths)); w=float(rng.uniform(*widths))
        t=float(rng.uniform(0,1));phi=angle+rng.normal(0,.085)
        vx,vy=np.cos(phi)*l,np.sin(phi)*l
        nx,ny=-np.sin(phi)*w,np.cos(phi)*w
        p=[(x,y),(x+vx*.43+nx*.45,y+vy*.43+ny*.45),(x+vx+nx*.4,y+vy+ny*.4),(x+vx*.83-nx*.5,y+vy*.83-ny*.5),(x+vx*.08-nx*.35,y+vy*.08-ny*.35)]
        pix=tuple(np.clip(base*(1-t)+target*t,0,255).astype(int))+(int(rng.uniform(opacity[0],opacity[1])),)
        d.polygon([(a*R,b*R) for a,b in p],fill=pix)
    arr=np.array(im.resize((W,H),Image.Resampling.LANCZOS))
    alpha=arr[:,:,3].astype(np.float32)*clip
    if seed_texture:alpha*=np.clip(.7+n4*.55+.1*gr,.03,1)
    arr[:,:,3]=np.uint8(alpha+.5);arr[arr[:,:,3]==0,:3]=0
    layer.alpha_composite(Image.fromarray(arr))

def generate():
    layers=[]
    # Broad regions purposely cross the picture edges. No horizon, subject,
    # perspective, iconic object, ellipse, or mirrored marks.
    ground=make_rgba(tex('160f17','37212d',np.clip(.28+n1*.19+n2*.08+np.exp(-((X-.22)**2+(Y-.45)**2)*8)*.32,0,1)),255)
    layers.append(('01-wine-ground.png','Wine-black ground',ground))
    ox=empty()
    p1=[(-45,20),(258,-44),(399,53),(441,164),(366,213),(389,296),(303,353),(218,319),(115,380),(-45,284)]
    paint(ox,p1,'401728','a34b5d',.51+n1*.18+n2*.15+n3*.06,3.0,1,.07,.55)
    p2=[(-28,128),(76,65),(192,91),(238,153),(338,103),(372,181),(291,227),(188,207),(67,281),(-26,225)]
    paint(ox,p2,'5d2437','a24d5d',.56+n2*.27+n3*.09,4,.66,.28,1.2)
    p3=[(554,-42),(1005,-33),(1004,292),(916,266),(851,210),(776,247),(682,203),(700,131),(568,92)]
    paint(ox,p3,'311b2a','7c364b',.48+n1*.20+n2*.14,3.3,.96,.08,.6)
    p4=[(111,317),(253,351),(343,324),(396,395),(361,469),(264,536),(143,523),(66,602),(-20,546),(-16,415)]
    paint(ox,p4,'441d30','6c2c40',.58+n1*.18+n3*.15,3.2,.90,.11,.7)
    glaze=[(15,111),(149,72),(221,134),(209,232),(137,279),(87,248),(8,281),(-28,227)]
    paint(ox,glaze,'4d203b','af5865',.63+n1*.11+n3*.12,3,.47,.47,2.8)
    glaze2=[(789,-18),(988,-14),(975,134),(919,172),(843,113),(846,68)]
    paint(ox,glaze2,'43263d','985567',.52+n2*.18+n3*.09,2,.42,.43,3)
    knife_marks(ox,p2,1200,'542337','dc9090',-0.8,(5,30),(.3,3.2),(7,85))
    knife_marks(ox,p4,500,'1d1321','ad566a',.82,(6,34),(.5,3.0),(7,58))
    knife_marks(ox,p3,520,'412437','ba5a6b',-.32,(10,34),(.4,2.7),(5,55))
    layers.append(('02-oxide-fields.png','Oxide fields',ox))
    sc=empty()
    # Dusty underpainting planes displace the red field; ragged palette-knife
    # edges coexist with quieter geometric boundaries.
    p5=[(77,4),(168,-29),(224,50),(185,102),(225,134),(173,164),(100,111),(58,53)]
    paint(sc,p5,'75374d','c38c83',.38+n1*.22+n2*.21,4,.87,.18,.8)
    p6=[(215,214),(331,158),(378,203),(369,251),(450,300),(400,378),(328,346),(269,368),(184,320)]
    paint(sc,p6,'6f3246','d38283',.42+n1*.16+n2*.21+n3*.09,3.3,.91,.20,.6)
    p7=[(717,335),(851,278),(970,328),(998,418),(926,469),(819,422),(744,447),(688,400)]
    paint(sc,p7,'5e2a40','9d5365',.47+n1*.20+n2*.15,4.4,.75,.19,1.1)
    p8=[(79,478),(189,444),(204,521),(163,556),(107,547),(26,626),(-12,595),(3,531)]
    paint(sc,p8,'592c42','b27876',.45+n2*.22,5,.58,.35,1.4)
    # A blunt dragged brush does not exactly follow the underlying shapes.
    v=[(290,121),(316,113),(342,128),(375,159),(332,225),(301,244),(259,225),(281,170)]
    paint(sc,v,'8d4559','c77b79',.60+n2*.14+n3*.16,2,.44,.39,1.9)
    knife_marks(sc,v,480,'7f3d55','e4a5a1',-.83,(15,85),(.3,4.8),(8,84))
    knife_marks(sc,p6,950,'722c43','e4a6a0',-0.7,(4,45),(.25,3.8),(13,76))
    knife_marks(sc,p8,410,'3c2636','af7a7b',-.62,(3,39),(.35,2.0),(6,61))
    layers.append(('03-scumbled-rose.png','Scumbled rose',sc))
    pat=empty()
    # The cold mass is discontinuous and cut into several directional blocks,
    # not a horizontal band or receding shape. Deep and bright patina rubs.
    p9=[(493,-20),(620,-30),(641,77),(582,114),(620,188),(583,260),(501,285),(467,222),(497,166),(437,102)]
    paint(pat,p9,'183137','3c8680',.35+n1*.19+n2*.25,4.4,.96,.11,.5)
    p10=[(530,154),(603,125),(678,184),(739,160),(817,241),(798,324),(710,356),(651,310),(595,363),(521,294),(550,239)]
    paint(pat,p10,'235455','65b1a2',.43+n1*.21+n2*.22+n3*.08,3.4,1,.12,.55)
    p11=[(603,190),(666,210),(700,192),(767,252),(739,287),(674,280),(634,324),(582,296),(599,248)]
    paint(pat,p11,'2a625f','9bd3b1',.38+n2*.23+n3*.10,4.7,.85,.20,.6)
    p12=[(664,378),(715,349),(757,392),(722,456),(757,497),(673,559),(569,526),(534,460),(583,429)]
    paint(pat,p12,'173940','387c76',.42+n1*.19+n2*.21,4.1,.95,.12,.55)
    p13=[(352,532),(442,494),(506,550),(553,578),(509,675),(389,675),(389,616),(317,591)]
    paint(pat,p13,'1c353d','427f76',.44+n2*.26+n3*.08,3.8,.80,.21,1.)
    wash=[(622,138),(693,164),(720,206),(698,256),(655,264),(640,307),(612,294),(628,252),(605,208)]
    paint(pat,wash,'2a7c77','a8c8a0',.59+n2*.24+n3*.11,2,.54,.34,1.6)
    knife_marks(pat,wash,660,'3b938a','dcceaa',.74,(15,63),(.3,3.7),(6,82))
    knife_marks(pat,p10,1420,'2c6461','8fbeac',.83,(3,34),(.35,2.7),(12,84))
    knife_marks(pat,p11,480,'2c655e','c9d8ad',.82,(5,45),(.35,2.3),(13,95))
    knife_marks(pat,p12,760,'152b36','73b5a3',-1.12,(3,32),(.25,2.5),(10,82))
    knife_marks(pat,p13,490,'17343f','679989',.85,(4,25),(.3,3.2),(8,75))
    # Offset scrape echoes the active cold field without mirroring it.
    sliver=[(118,345),(171,313),(219,321),(247,308),(258,315),(211,341),(176,340),(135,367),(113,365)]
    paint(pat,sliver,'26393f','699687',.46+n2*.22+n3*.10,2.6,.63,.26,.8)
    knife_marks(pat,sliver,210,'30423f','91bb9f',-.43,(4,30),(.3,2.1),(9,96))
    layers.append(('04-displaced-patina.png','Displaced patina',pat))
    ink=empty()
    # One angular counterforce in black. Uneven broad knife-rag body, with
    # partially exposed interfaces. Avoid perfect bar/polygon uniformity.
    p14=[(241,-28),(320,-20),(353,68),(419,127),(404,183),(471,220),(443,291),(501,346),(485,408),(561,462),(551,508),(624,557),(598,661),(528,670),(538,609),(486,552),(439,523),(451,474),(399,416),(419,359),(356,315),(388,257),(323,217),(341,154),(275,96)]
    paint(ink,p14,'110e18','332330',.38+n1*.14+n2*.12+n3*.06,3.8,.97,.08,.5)
    p15=[(259,356),(329,317),(387,333),(423,373),(386,423),(314,416),(263,450),(207,421),(229,384)]
    paint(ink,p15,'100f19','382734',.35+n2*.20,3.9,.77,.19,.7)
    p16=[(760,-24),(837,-20),(886,39),(860,91),(829,104),(784,66),(803,31)]
    paint(ink,p16,'160f1b','352737',.38+n2*.24,2.8,.8,.11,.7)
    p17=[(835,480),(952,458),(997,516),(997,675),(895,675),(840,624),(865,572),(800,533)]
    paint(ink,p17,'160f18','3a2c37',.36+n1*.13+n2*.20,4.5,.9,.09,.7)
    crease=[(337,136),(358,122),(431,177),(425,206),(466,232),(447,273),(471,303),(445,335),(420,304),(436,254),(376,220),(390,184)]
    paint(ink,crease,'16101c','5b3546',.28+n2*.20+n3*.1,1.9,.57,.27,1.3)
    knife_marks(ink,crease,450,'261726','956975',.9,(8,60),(.35,2.3),(5,62))
    knife_marks(ink,p14,1600,'100e18','744655',.96,(5,33),(.3,3.3),(7,60))
    knife_marks(ink,p17,350,'1b131d','755c60',-.67,(4,22),(.5,2.1),(5,47))
    layers.append(('05-ink-counterforce.png','Ink counterforce',ink))
    gilt=empty()
    # Selective broken seam at the pressure point. No full outline, circle,
    # star or decorative symbol; direct contrast in a compact cluster.
    golds=[
      [(402,98),(408,94),(443,115),(454,131),(479,151),(488,160),(483,169),(469,157),(448,143),(437,128),(417,118)],
      [(478,171),(488,173),(500,189),(499,215),(511,222),(507,235),(501,250),(510,264),(501,269),(491,250),(493,230),(486,220),(487,202),(476,189)],
      [(507,282),(513,277),(520,287),(512,303),(525,319),(523,331),(519,333),(511,319),(503,307),(506,293)],
      [(529,350),(532,346),(541,354),(539,364),(535,367)],
      [(448,124),(454,121),(469,137),(466,139)],
      [(516,304),(520,305),(537,330),(532,329)],
    ]
    for i,p in enumerate(golds):
        paint(gilt,p,'996c49','f2d49d',.61+n2*.14+n3*.13,1.25,.91,.15,.24)
        knife_marks(gilt,p,105,'795342','f5dfaf',.87,(1.5,15),(.20,1.45),(20,140))
    # Less saturated fragments, visibly subordinate to the seam.
    dust=[[(702,129),(727,118),(735,124),(715,134)],[(204,387),(213,378),(219,383),(210,394)],[(783,422),(796,414),(800,420),(790,426)],[(345,493),(353,487),(359,494),(350,500)]]
    for p in dust:paint(gilt,p,'90624e','bd9e71',.44+n3*.18,1.2,.79,.31,.38)
    layers.append(('06-broken-gilt-seam.png','Broken gilt seam',gilt))
    return layers
def digest(b):return hashlib.sha256(b).hexdigest()
def png(im):
    z=io.BytesIO();im.save(z,'PNG',compress_level=7);return z.getvalue()
def compose(layers):
    a=empty()
    for _,_,i in layers:a.alpha_composite(i)
    return a
def save(out,icon,layers):
    out.mkdir(parents=True,exist_ok=False)
    comp=compose(layers); layer_bytes={name:png(im) for name,_,im in layers};cmb=png(comp)
    thumb=comp.copy();thumb.thumbnail((256,256),Image.Resampling.LANCZOS)
    tm=png(thumb)
    root=ET.Element('image',{'version':'0.0.6','w':str(W),'h':str(H),'name':'Counterpoint in Oxide','xres':'72','yres':'72'})
    stack=ET.SubElement(root,'stack')
    assert len(layers)==6
    for i,(name,title,im) in enumerate(reversed(layers)):
        ET.SubElement(stack,'layer',{'name':title,'src':'data/'+name,'opacity':'1.0','visibility':'visible','composite-op':'svg:src-over','x':'0','y':'0','selected':'true' if i==0 else 'false'})
    xml=ET.tostring(root,encoding='utf-8',xml_declaration=True)
    manifest=''.join(name+'\t'+title+'\n' for name,title,_ in layers).encode()
    def write(name,b):
        with (out/name).open('xb') as f:f.write(b)
    for name,blob in layer_bytes.items():write(name,blob)
    write('composite.png',cmb);write('stack.xml',xml);write('layers.tsv',manifest)
    preview=comp.convert('RGB');preview.thumbnail((720,480),Image.Resampling.LANCZOS)
    pr=io.BytesIO();preview.save(pr,'JPEG',quality=93,subsampling=0);write('preview.jpg',pr.getvalue())
    def put(z,name,data,method=zipfile.ZIP_STORED):
        i=zipfile.ZipInfo(name,(1980,1,1,0,0,0));i.compress_type=method;i.create_system=3;i.external_attr=0o100644<<16;z.writestr(i,data)
    with zipfile.ZipFile(out/'counterpoint-in-oxide.ora','x') as z:
        put(z,'mimetype',b'image/openraster');put(z,'stack.xml',xml);put(z,'mergedimage.png',cmb);put(z,'Thumbnails/thumbnail.png',tm)
        for name,blob in layer_bytes.items():put(z,'data/'+name,blob)
    with zipfile.ZipFile(out/'counterpoint-in-oxide.ora') as z:
        assert z.namelist()[0]=='mimetype' and z.testzip() is None
        c=empty()
        for name,_,_ in layers:c.alpha_composite(Image.open(io.BytesIO(z.read('data/'+name))).convert('RGBA'))
        assert c.tobytes()==comp.tobytes()
        assert Image.open(io.BytesIO(z.read('mergedimage.png'))).tobytes()==comp.tobytes()
    hidden=compose(layers[:-1]);diff=np.any(np.array(comp)!=np.array(hidden),axis=2)
    assert int(diff.sum())>1000
    info={'title':'Counterpoint in Oxide','dimensions':[W,H],'seed':SEED,
        'provenance':'Original deterministic code-authored nonrepresentational raster study; no fetched artwork; no native painting or physical material claim. The source icon informs hue families only.',
        'palette_source_icon_sha256':digest(icon.read_bytes()),'composite_sha256':digest(cmb),'layer_manifest_sha256':digest(manifest),
        'layers':[{'file':name,'title':title,'sha256':digest(layer_bytes[name]),'nonzero_alpha_pixels':int(np.count_nonzero(np.array(im)[:,:,3]))} for name,title,im in layers],
        'gilt_hide_changed_pixels':int(diff.sum()),'ora_sha256':digest((out/'counterpoint-in-oxide.ora').read_bytes()),'license':'Original study provided as editable showcase fixture.'}
    write('provenance.json',(json.dumps(info,indent=2)+'\n').encode())
    print(json.dumps(info,indent=2))
def main():
    p=argparse.ArgumentParser();p.add_argument('--icon',type=Path,required=True);p.add_argument('--out',type=Path);p.add_argument('--preview-stdout',action='store_true');args=p.parse_args()
    assert args.icon.is_file()
    layers=generate()
    if args.preview_stdout:
        import base64
        im=compose(layers).convert('RGB');im.thumbnail((820,560),Image.Resampling.LANCZOS)
        z=io.BytesIO();im.save(z,'JPEG',quality=90,subsampling=0)
        print(base64.b64encode(z.getvalue()).decode())
    elif args.out:save(args.out,args.icon,layers)
    else:p.error('specify --out or --preview-stdout')
if __name__=='__main__':main()
