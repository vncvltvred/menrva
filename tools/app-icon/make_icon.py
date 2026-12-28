"""Generate all Menrva Sentinel Nib application icons from the selected vector masters.

The responsive compact master is used at 16–24px, not a downsample of the detailed
art. Inkscape renders SVG, Pillow writes Windows ICO and opaque iOS PNG. The
generated files are committed, so normal platform builds need neither tool.
Run from anywhere: python tools/app-icon/make_icon.py
"""
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from PIL import Image
from sentinel_nib import svg, adaptive_source

ROOT = Path(__file__).resolve().parents[2]
ASSETS = ROOT / "assets/app-icon"
RES = ROOT / "android/app/src/main/res"
KEY = "c6-nib"
SVG_NS = "http://www.w3.org/2000/svg"
ET.register_namespace("", SVG_NS)

def tag(n):
    return f"{{{SVG_NS}}}{n}"

def render(source, out, n, renderer, scratch):
    out.parent.mkdir(parents=True, exist_ok=True)
    p = scratch / "render.svg"
    p.write_text(source, encoding="utf-8")
    subprocess.run([renderer, str(p), f"--export-filename={out}", f"--export-width={n}", f"--export-height={n}"], check=True)
    with Image.open(out) as im:
        if im.size != (n, n) or im.mode != "RGBA":
            raise ValueError(f"Invalid raster {out}: {im.size}/{im.mode}")

def main():
    renderer = shutil.which("inkscape")
    if not renderer:
        raise SystemExit("Inkscape required to regenerate the icon assets")
    ASSETS.mkdir(parents=True, exist_ok=True)
    full, compact = svg(KEY, True, False), svg(KEY, False, False)
    (ASSETS / "sentinel-nib.svg").write_text(full, encoding="utf-8")
    (ASSETS / "sentinel-nib-compact.svg").write_text(compact, encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix="menrva-icon-") as t:
        scratch = Path(t)
        images = {}
        for n in (16, 20, 24, 32, 40, 48, 64, 128, 256, 512, 1024):
            p = scratch / f"{n}.png"
            render(compact if n <= 24 else full, p, n, renderer, scratch)
            images[n] = p
        for n in (256, 512, 1024):
            for name in ("menrva", "menrva-mini"):
                shutil.copyfile(images[n], ASSETS / f"{name}-{n}.png")
        for n in (16, 24, 32, 48, 64, 128, 256, 512):
            dest = ASSETS / "hicolor" / f"{n}x{n}" / "apps/menrva.png"
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(images[n], dest)
        # Feed exact responsive raster sizes to Windows instead of asking the
        # ICO encoder to shrink the high-density 256px master into each slot.
        sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256)
        ico = [Image.open(images[n]).convert("RGBA") for n in sizes]
        ico[-1].save(ASSETS / "menrva.ico", sizes=[(n, n) for n in sizes], append_images=ico[:-1])
        with Image.open(ASSETS / "menrva.ico") as actual:
            assert actual.ico.sizes() == {(n, n) for n in sizes}
            for n, expected in zip(sizes, ico):
                assert actual.ico.getimage((n, n)).convert("RGBA").tobytes() == expected.tobytes(), n
        for im in ico:
            im.close()
        # Rounded presentation image for documentation; platform icon stays opaque.
        shutil.copyfile(images[1024], ASSETS / "menrva-ios-preview-1024.png")
        # iOS applies its own rounded mask. Its source must have no alpha.
        p = scratch / "square.png"
        render(svg(KEY, True, True), p, 1024, renderer, scratch)
        with Image.open(p) as square:
            assert square.getchannel("A").getextrema() == (255, 255)
            square.convert("RGB").save(ASSETS / "menrva-ios-1024.png", optimize=True)
        render(adaptive_source(True, "background"), RES / "drawable-nodpi/ic_launcher_menrva_background.png", 432, renderer, scratch)
        for density, n in (("mdpi", 108), ("hdpi", 162), ("xhdpi", 216), ("xxhdpi", 324), ("xxxhdpi", 432)):
            # The 108dp output is masked down to its middle 72dp by Android.
            render(adaptive_source(n >= 216, "foreground"), RES/f"drawable-{density}/ic_launcher_foreground.png", n, renderer, scratch)
            render(adaptive_source(False, "mono"), RES/f"drawable-{density}/ic_launcher_monochrome.png", n, renderer, scratch)
        render(full, RES / "drawable-nodpi/procraft_mark.png", 1350, renderer, scratch)
    print("Menrva Sentinel Nib platform assets generated and ICO sizes verified")

if __name__ == "__main__":
    main()
