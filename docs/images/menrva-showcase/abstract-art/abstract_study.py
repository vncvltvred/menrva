#!/usr/bin/env python3
"""Open Letters — original procedural color/value/edge study, 960×640.
Generate private showcase input only; not a reconstruction or a native app capture.
Dependencies: Pillow + NumPy. Usage: python abstract_study.py --output NEW_DIRECTORY
Use --preview for a single base64 JPEG sent to stdout, no files created.
"""

import argparse
import base64
import hashlib
import io
import json
from pathlib import Path

import numpy as np
import PIL
from PIL import Image, ImageDraw, ImageFilter

W, H = 960, 640
SEED = 0x4D454E525641
rng = np.random.default_rng(SEED)
YY, XX = np.mgrid[0:H, 0:W].astype(np.float32)
X = XX + 0.5
Y = YY + 0.5
RGBA = (W, H)
PAL = {
    "ink": "#0C0B10",
    "wine": "#6B263A",
    "deep_wine": "#33121F",
    "rose": "#BE626B",
    "rose_light": "#D67D86",
    "ochre": "#D49B65",
    "gold": "#F0C892",
    "cream": "#F5D9AD",
    "verdigris": "#3FAEA5",
    "verdigris_light": "#72E4D0",
}
TITLE = "Open Letters"
LUMA = np.array([0.2126, 0.7152, 0.0722], np.float64)


def color(s):
    if isinstance(s, str):
        s = PAL.get(s, s).lstrip("#")
        return np.array([int(s[i : i + 2], 16) for i in (0, 2, 4)], np.float32)
    return np.array(s, np.float32)


def linear(c):
    x = np.asarray(c, np.float64) / 255
    return np.where(x <= 0.04045, x / 12.92, ((x + 0.055) / 1.055) ** 2.4)


def srgb(c):
    c = np.clip(c, 0, 1)
    return (
        np.where(c <= 0.0031308, 12.92 * c, 1.055 * np.power(c, 1 / 2.4) - 0.055) * 255
    )


def yv(c):
    return float(linear(c) @ LUMA)


# One artistic pair of nominal display-relative photometric equals.
# No individual observer, viewing condition or physical material is inferred.
EQ_WARM = np.array([191, 105, 115], np.uint8)
EQ_COOL = np.rint(
    srgb(linear(color("verdigris")) * yv(EQ_WARM) / yv(color("verdigris")))
).astype(np.uint8)


def noise(w, h):
    raw = rng.integers(0, 256, size=(h, w), dtype=np.uint8)
    return (
        np.asarray(
            Image.fromarray(raw, "L").resize(RGBA, Image.Resampling.BICUBIC), np.float32
        )
        / 127.5
        - 1
    )


fine = rng.uniform(-1, 1, (H, W)).astype(np.float32)
mid = noise(156, 97)
coarse = noise(33, 24)
broad = noise(9, 7)
fibres = noise(130, 560)
grain = 0.48 * fine + 0.30 * mid + 0.16 * coarse + 0.06 * fibres
painter = 0.52 * coarse + 0.36 * broad + 0.12 * fibres


def sstep(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def mix(a, b, amount):
    amount = np.clip(amount, 0, 1)
    return a * (1 - amount[..., None]) + b * amount[..., None]


def expfield(cx, cy, sx, sy, angle=0.0, power=2):
    angle = np.deg2rad(angle)
    dx, dy = X - cx, Y - cy
    u = (np.cos(angle) * dx + np.sin(angle) * dy) / sx
    v = (-np.sin(angle) * dx + np.cos(angle) * dy) / sy
    return np.exp(-(np.abs(u) ** power + np.abs(v) ** power))


def poly(points, blur=0):
    S = 3
    m = Image.new("L", (W * S, H * S))
    ImageDraw.Draw(m).polygon(
        [(round(x * S), round(y * S)) for x, y in points], fill=255
    )
    m = m.resize(RGBA, Image.Resampling.LANCZOS)
    if blur:
        m = m.filter(ImageFilter.GaussianBlur(blur))
    return np.asarray(m, np.float32) / 255


def stroke(points, width, blur=0):
    S = 3
    m = Image.new("L", (W * S, H * S))
    pts = [(round(x * S), round(y * S)) for x, y in points]
    d = ImageDraw.Draw(m)
    d.line(pts, fill=255, width=max(1, round(width * S)), joint="curve")
    r = width * S * 0.5
    for px, py in (pts[0], pts[-1]):
        d.ellipse(
            (round(px - r), round(py - r), round(px + r), round(py + r)), fill=255
        )
    m = m.resize(RGBA, Image.Resampling.LANCZOS)
    if blur:
        m = m.filter(ImageFilter.GaussianBlur(blur))
    return np.asarray(m, np.float32) / 255


def blank():
    return Image.new("RGBA", RGBA)


def rgba(rgb, alpha):
    rgb = np.broadcast_to(rgb, (H, W, 3)).copy()
    a = np.rint(np.clip(alpha, 0, 1) * 255).astype(np.uint8)
    rgb = np.rint(np.clip(rgb, 0, 255)).astype(np.uint8)
    rgb[a == 0] = 0
    return Image.fromarray(np.dstack([rgb, a]), "RGBA")


def add(layer, mask, pigment, opacity=1.0, texture=0.0, tone=None):
    rgb = np.broadcast_to(color(pigment), (H, W, 3)).copy()
    if tone is not None:
        rgb += tone[..., None]
    if texture:
        rgb += (grain * texture + painter * texture * 0.55)[..., None]
    return Image.alpha_composite(layer, rgba(rgb, np.clip(mask * opacity, 0, 1)))


def add_rgb(layer, mask, rgb, opacity=1.0):
    return Image.alpha_composite(layer, rgba(rgb, np.clip(mask * opacity, 0, 1)))


layers = []


def finish(name, label, image):
    assert image.size == RGBA and image.mode == "RGBA"
    layers.append((name, label, image))


# 01. The dark priming is chromatic, not dead black; the grain is a restrained
# printable scalar modulation rather than a random image copied from elsewhere.
warm = expfield(180, 210, 550, 610, -26)
cool = expfield(815, 460, 380, 440, 22)
light = expfield(370, 80, 420, 170, -16)
ground = np.broadcast_to(color("ink"), (H, W, 3)).copy()
ground = mix(ground, color([53, 21, 33]), 0.80 * warm)
ground = mix(ground, color([17, 35, 38]), 0.67 * cool)
ground = mix(ground, color([78, 33, 43]), 0.24 * light)
ground += (painter * 9 + grain * 4.2)[..., None]
finish(
    "01-chromatic-ground.png",
    "Wine-black chromatic ground",
    rgba(ground, np.ones((H, W), np.float32)),
)

# 02. Broad irregular plates. No skyline, figures, objects, typography or
# UI markings: only interpenetrating oblique color fields.
p = blank()
m = poly([(-95, 135), (324, -24), (544, 127), (365, 574), (-35, 532)])
t = sstep(-80, 540, X - 0.26 * Y)
rgb = mix(np.broadcast_to(color([67, 23, 40]), (H, W, 3)), color([124, 45, 66]), t)
rgb += (8 * painter + 5 * grain)[..., None]
p = add_rgb(p, m, rgb, 0.91)
p = add(
    p, poly([(85, -35), (224, -10), (799, 640), (632, 673)], 0.55), "deep_wine", 0.85, 5
)
m = poly([(606, 22), (1030, 194), (992, 585), (752, 664), (510, 408)])
r = mix(
    np.broadcast_to(color([20, 44, 48]), (H, W, 3)),
    color([39, 88, 84]),
    sstep(720, 1110, X + 0.32 * Y),
)
r += (painter * 7 + grain * 4)[..., None]
p = add_rgb(p, m, r, 0.93)
p = add(
    p,
    poly([(-40, 498), (338, 370), (512, 493), (421, 683), (-10, 678)], 0.45),
    [77, 34, 49],
    0.93,
    8,
)
p = add(
    p, expfield(133, 399, 171, 27, -31) * (0.72 + 0.22 * coarse), [138, 65, 75], 0.39, 8
)
p = add(
    p,
    expfield(737, 535, 245, 30, -22) * (0.61 + 0.22 * coarse),
    [47, 110, 100],
    0.68,
    8,
)
# A soft lost edge beside nearby hard planes, useful for a native edge view.
p = add(
    p, expfield(816, 177, 105, 172, 32) * (0.76 + 0.15 * coarse), [67, 110, 99], 0.40, 7
)
finish("02-oblique-planes.png", "Scumbled oblique plates", p)

# 03. The near-equal Y pair has an exactly flat sample patch on each side of
# a clear shared diagonal. Texture is introduced only away from the samples.
# These remain aesthetic painted forms, not a swatch chart.
p = blank()
left = [(175, 211), (423, 109), (553, 346), (303, 456)]
right = [(423, 109), (727, 163), (783, 414), (553, 346)]
pair = [
    (left, EQ_WARM, (338, 263), [103, 40, 53]),
    (right, EQ_COOL, (642, 325), [19, 62, 62]),
]
for points, c, (cx, cy), shadow in pair:
    mask = poly(points)
    flat = expfield(cx, cy, 88, 70, -8, power=8)
    # Smooth texture envelope and edge modulation; exact interior plateau.
    variation = (1 - expfield(cx, cy, 56, 42, 0, power=16)) * (0.27 + 0.73 * (1 - flat))
    t = variation * np.clip(
        0.40 + 0.36 * painter + 0.16 * np.sin(0.039 * X - 0.024 * Y), 0, 0.86
    )
    rgb = mix(np.broadcast_to(color(c), (H, W, 3)), color(shadow), t * 0.40)
    rgb += (variation * (grain * 5 + coarse * 4))[..., None]
    # exact rectangular central control with eased surround, no visible border
    central = (np.abs(X - cx) < 33) & (np.abs(Y - cy) < 25)
    rgb[central] = c
    p = add_rgb(p, mask, rgb)
# Thin scraped pigment seams near outer edges (away from the exact control patches).
p = add(
    p, stroke([(180, 216), (250, 190), (322, 162)], 2.7, 0.25), [220, 131, 135], 0.75, 4
)
p = add(
    p, stroke([(690, 159), (722, 164), (755, 298)], 2.1, 0.3), [82, 182, 167], 0.73, 3
)
finish("03-equal-value-hinge.png", "Equal-value rose and verdigris hinge", p)

# 04. A fractured ellipse, warm oil-like amber and gold, with two different
# edge profiles. Its center is deliberately empty and asymmetrical.
p = blank()
theta = np.deg2rad(-23)
u = np.cos(theta) * (X - 510) + np.sin(theta) * (Y - 310)
v = -np.sin(theta) * (X - 510) + np.cos(theta) * (Y - 310)
rho = np.sqrt((u / 341) ** 2 + (v / 228) ** 2)
ang = np.mod(np.degrees(np.arctan2(v / 228, u / 341)), 360)


def angular(a, b, fade):
    return sstep(a, a + fade, ang) * (1 - sstep(b - fade, b, ang))


angle = angular(181, 345, 4.5) + angular(28, 109, 5.5)
edge = 0.052 + 0.012 * np.sin(np.deg2rad(ang * 3 + 16)) + 0.009 * coarse
center = 1 + 0.004 * coarse + 0.002 * mid
delta = np.abs(rho - center)
mask = (1 - sstep(edge - 0.003, edge + 0.003, delta)) * np.clip(angle, 0, 1)
shade = np.clip(
    0.12
    + 0.23 * np.cos(np.deg2rad(ang - 217))
    + 0.64 * sstep(0.947, 1.054, rho)
    + 0.12 * painter,
    0,
    1,
)
rgb = mix(np.broadcast_to(color("ochre"), (H, W, 3)), color("cream"), shade)
rgb += (painter * 8 + grain * 5)[..., None]
p = add_rgb(p, mask, rgb, 0.98)
# Selective glints along the curved impasto-like stroke rather than an
# evenly illuminated outline; broken by existing directional grain.
glint = (
    (1 - sstep(0.003, 0.010, np.abs(rho - 1.029 + 0.004 * coarse)))
    * (angular(219, 275, 7) + angular(296, 328, 5))
    * (0.58 + 0.35 * np.clip(mid + 0.36, 0, 1))
)
p = add(p, glint, [254, 228, 183], 0.75, 3.0)
# Counter-edge: a broad translucent glaze versus the abrupt gold cut.
soft = (
    np.exp(-(((rho - 0.924) / 0.047) ** 2))
    * angular(185, 305, 11)
    * (0.81 + 0.12 * coarse)
)
p = add(p, soft, [141, 70, 56], 0.48, 6)
# Very thin interrupted offset marks echo the ellipse without turning it into a diagram.
rim = (1 - sstep(0.003, 0.008, np.abs(rho - 1.099))) * (
    angular(226, 290, 4) + angular(45, 94, 5)
)
p = add(p, rim, [210, 143, 96], 0.85, 4)
inner = (1 - sstep(0.0025, 0.006, np.abs(rho - 0.865))) * angular(190, 233, 5)
p = add(p, inner, [244, 208, 159], 0.68, 2)
finish("04-fractured-gilded-arc.png", "Fractured gilt arc and soft glaze", p)

# 05. A deliberate black counterstroke. Sharp edge on one side, feathered
# dry-brush fringe on the other, cut by a few long translucent marks.
p = blank()
m = poly([(19, 542), (816, 151), (839, 170), (49, 574)])
r = mix(
    np.broadcast_to(color([12, 11, 17]), (H, W, 3)),
    color([43, 24, 34]),
    sstep(340, 1150, X + 0.31 * Y),
)
r += (grain * 3.5 + painter * 4)[..., None]
p = add_rgb(p, m, r, 0.97)
m = stroke([(40, 558), (287, 437), (513, 328), (833, 173)], 8.5, 1.9) * (
    0.66 + 0.30 * mid
)
p = add(p, m, [20, 17, 23], 0.67, 6)
p = add(
    p, stroke([(118, 557), (350, 448), (558, 348)], 2.8, 0.3), [109, 55, 62], 0.85, 4
)
# Offset geometric shard at right, intentionally sharp against a soft wash.
p = add(
    p, poly([(788, 186), (884, 208), (847, 560), (794, 531)]), [32, 71, 71], 0.91, 5
)
p = add(
    p, poly([(811, 205), (828, 210), (800, 474), (785, 468)]), [69, 153, 145], 0.88, 4
)
p = add(
    p,
    stroke([(790, 527), (852, 552), (927, 524)], 1.65, 0.22),
    [150, 194, 169],
    0.84,
    3,
)
finish("05-ink-counterstroke.png", "Ink counterstroke and precise planes", p)

# 06. Sparse dry-brush scars and mineral-like accents. The accents are
# deliberately grouped, not distributed across the equal-Y control patches.
p = blank()


def scuffs(cx, cy, n, angle, spread, length, pigment, opacity):
    # Build clustered strokes at supersampled resolution once; no repeated
    # full-canvas rasterization per bristle.
    S = 3
    m = Image.new("L", (W * S, H * S))
    d = ImageDraw.Draw(m)
    for _ in range(n):
        px = cx + rng.normal(0, spread[0])
        py = cy + rng.normal(0, spread[1])
        a = angle + rng.normal(0, 0.13)
        ln = rng.uniform(length[0], length[1])
        qx = px + ln * np.cos(a)
        qy = py + ln * np.sin(a)
        d.line(
            [(round(px * S), round(py * S)), (round(qx * S), round(qy * S))],
            fill=int(rng.integers(35, 190)),
            width=int(rng.integers(2, 7)),
        )
    m = m.resize(RGBA, Image.Resampling.LANCZOS)
    return add(blank(), np.asarray(m, np.float32) / 255, pigment, opacity, 5)


for args in [
    (128, 311, 140, -0.46, (44, 34), (4, 33), [160, 72, 84], 0.77),
    (713, 529, 140, -0.42, (65, 19), (5, 28), [92, 163, 140], 0.73),
    (766, 82, 65, 0.20, (52, 11), (3, 21), [191, 133, 94], 0.80),
    (303, 537, 75, -0.53, (48, 19), (3, 26), [197, 126, 90], 0.78),
]:
    p = Image.alpha_composite(p, scuffs(*args))
p = add(p, poly([(83, 104), (101, 98), (115, 112), (96, 120)]), "gold", 0.97, 4)
p = add(p, poly([(126, 92), (133, 89), (140, 96), (133, 100)]), "rose_light", 0.80, 3)
p = add(
    p,
    poly([(882, 420), (899, 404), (904, 436), (891, 448)]),
    "verdigris_light",
    0.90,
    3,
)
p = add(p, poly([(853, 444), (862, 435), (864, 455), (854, 460)]), "gold", 0.89, 3)
p = add(
    p, stroke([(149, 476), (174, 464), (188, 465)], 2.2, 0.3), [228, 175, 126], 0.92, 3
)
p = add(
    p,
    stroke([(291, 547), (373, 507), (402, 495)], 1.55, 0.25),
    [251, 219, 166],
    0.77,
    2,
)
p = add(
    p, stroke([(714, 549), (762, 535), (799, 538)], 1.7, 0.3), [109, 194, 171], 0.88, 2
)
finish("06-patina-and-scrapes.png", "Verdigris patina and dry gold scrapes", p)

composite = blank()
for _, _, im in layers:
    composite = Image.alpha_composite(composite, im)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def png(im):
    out = io.BytesIO()
    im.save(out, format="PNG", compress_level=7, optimize=False)
    return out.getvalue()


def preview_bytes():
    im = composite.convert("RGB")
    im.thumbnail((840, 560), Image.Resampling.LANCZOS)
    out = io.BytesIO()
    im.save(out, format="JPEG", quality=89, subsampling=0)
    return out.getvalue()


def metadata(file_data):
    p1 = (338, 263)
    p2 = (642, 325)
    observed = [list(composite.getpixel(p)[:3]) for p in (p1, p2)]
    # Source invariant: actual composite retains the computed display-code pair.
    assert observed[0] == EQ_WARM.tolist() and observed[1] == EQ_COOL.tolist(), observed
    return {
        "title": TITLE,
        "dimensions": [W, H],
        "seed": SEED,
        "method": "Original deterministic procedural painting of nonliteral authored mathematical fields, polygon masks, elliptical arcs and seeded dry pigment-like scuffs. No external artwork, image trace, icon reproduction, UI screenshot, or physical paint simulation.",
        "composition": "Six full-canvas normal straight RGBA PNG layers, bottom-up layers.tsv in listed order. Exact composite computed by Pillow Image.alpha_composite; native engine import/render verified separately.",
        "palette_reference": {
            "asset": "assets/app-icon/menrva-1024.png",
            "source_sha256": "cc31a3f31fd081c984d4c492ef1d002732120b77b02af619385727345b50f6de",
            "svg": "assets/app-icon/sentinel-nib.svg",
            "source_swatches": PAL,
            "note": "The limited brand palette informs hue families, not the geometry of the artwork.",
        },
        "sample_pair": {
            "space": "nominal display sRGB/D65 relative Y (IEC-style standard encoding function; no physical calibration or individual observer claim)",
            "coordinates_0_based": {"warm": list(p1), "cool": list(p2)},
            "composite_srgb8": {"warm": observed[0], "cool": observed[1]},
            "relative_Y": {"warm": yv(observed[0]), "cool": yv(observed[1])},
            "absolute_delta_Y": abs(yv(observed[0]) - yv(observed[1])),
        },
        "study_points": {
            "hard_edge": "The shared diagonal from (423,109) to (553,346) and knife-like ink counterstroke; native edge map may find both pigment and shape detail.",
            "soft_edge": "Translucent verdigris wash around (816,177) and the gilt arc's internal glaze.",
            "geometry": "Fractured elliptical arc centred at (510,310), radii 341 and 228, orientation -23 degrees. Authored image-plane construction, not real-world scale or photographed perspective.",
        },
        "layers": [
            {
                "file": name,
                "name": label,
                "rgba_sha256": digest(im.tobytes()),
                "alpha_extrema": list(im.getchannel("A").getextrema()),
            }
            for name, label, im in layers
        ],
        "composite_rgba_sha256": digest(composite.tobytes()),
        "files": {
            name: {"sha256": digest(data), "bytes": len(data)}
            for name, data in sorted(file_data.items())
        },
        "software": {"Pillow": PIL.__version__, "numpy": np.__version__},
    }


def main():
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--preview", action="store_true")
    group.add_argument("--verify-only", action="store_true")
    group.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.preview:
        print(base64.b64encode(preview_bytes()).decode("ascii"))
        return
    files = {name: png(im) for name, _, im in layers}
    files["layers.tsv"] = "".join(
        f"{name}\t{label}\n" for name, label, _ in layers
    ).encode("utf8")
    files["composite.png"] = png(composite)
    files["preview.jpg"] = preview_bytes()
    meta = metadata(files)
    files["provenance.json"] = (
        json.dumps(meta, indent=2, sort_keys=True) + "\n"
    ).encode("utf8")
    if args.output is not None:
        args.output.mkdir(parents=True, exist_ok=False)
        for name, data in files.items():
            with (args.output / name).open("xb") as f:
                f.write(data)
    print(json.dumps(meta, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
