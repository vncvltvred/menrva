"""Verify generated Menrva platform assets without rendering or native SDKs."""
from pathlib import Path
from PIL import Image
import math
import xml.etree.ElementTree as ET

root = Path(__file__).resolve().parents[2]
assets = root / "assets/app-icon"
res = root / "android/app/src/main/res"
def read(p, n, mode="RGBA"):
    im = Image.open(p)
    assert im.size == (n, n) and im.mode == mode, p
    return im

def identical(a,b):
    assert a.read_bytes() == b.read_bytes(), (a,b)

for n in (256,512,1024):
    a=assets/f"menrva-{n}.png"
    identical(a,assets/f"menrva-mini-{n}.png")
    assert read(a,n).getpixel((0,0))[3] == 0
for n in (16,24,32,48,64,128,256,512):
    p=assets/f"hicolor/{n}x{n}/apps/menrva.png"
    assert read(p,n).getpixel((0,0))[3] == 0
with Image.open(assets/"menrva.ico") as ico:
    sizes=(16,20,24,32,40,48,64,128,256)
    assert ico.ico.sizes()=={(n,n) for n in sizes}
    for n in (16,24,32,48,64,128,256):
        assert ico.ico.getimage((n,n)).convert("RGBA").tobytes()==read(assets/f"hicolor/{n}x{n}/apps/menrva.png",n).tobytes()
read(assets/"menrva-ios-1024.png",1024,"RGB")
assert read(res/"drawable-nodpi/ic_launcher_menrva_background.png",432).getchannel("A").getextrema()==(255,255)
for density,n in (("mdpi",108),("hdpi",162),("xhdpi",216),("xxhdpi",324),("xxxhdpi",432)):
    for kind in ("foreground","monochrome"):
        im=read(res/f"drawable-{density}/ic_launcher_{kind}.png",n)
        a=im.getchannel("A")
        radius=max(math.hypot(x+.5-n/2,y+.5-n/2) for y in range(n) for x in range(n) if a.getpixel((x,y))>32)
        assert radius<=33*n/108,(density,kind,radius)
        if kind=="monochrome":
            assert all(p[:3]==(255,255,255) for p in im.getdata() if p[3]>250)
for path in (res/"mipmap-anydpi/ic_launcher.xml",root/"android/app/src/mini/res/mipmap-anydpi/ic_launcher.xml"):
    items=ET.parse(path).getroot()
    assert [x.attrib["{http://schemas.android.com/apk/res/android}drawable"] for x in items]==["@drawable/ic_launcher_menrva_background","@drawable/ic_launcher_foreground","@drawable/ic_launcher_monochrome"]
read(res/"drawable-nodpi/procraft_mark.png",1350)
print("Sentinel Nib assets: exact shared identity, desktop ICO/hicolor, opaque iOS, adaptive safe zone and themed monochrome verified")
