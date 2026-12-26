# Menrva app icon — Sentinel Nib

<img src="menrva-512.png" alt="Menrva Sentinel Nib: a gold, burgundy and teal M forms an owl's brows, over a fountain-pen nib" width="128">

The selected C6 Sentinel Nib combines Menrva's owl with the M monogram and a
fountain-pen nib, on a burgundy face with a restrained dark fade. Gold,
burgundy and bright teal remain the primary brand colours. Menrva and
Menrva Mini share this visual identity; their installed identities are unchanged.

- `sentinel-nib.svg` and `sentinel-nib-compact.svg`: editable masters with a
  simplified nib at 16–24px.
- `menrva-{1024,512,256}.png` and `menrva-mini-{1024,512,256}.png`: transparent
  owl silhouette for the desktop and shared artwork.
- `menrva-ios-1024.png`: opaque RGB full-bleed gradient for iOS's own mask.
- `menrva.ico`: Windows ICO with nine independently rendered exact sizes.
- `hicolor/<size>x<size>/apps/menrva.png`: Linux and compact Mac sources.
- Android Full and Mini share an adaptive gradient, isolated foreground and
  one-colour alpha-cutout owl, checked within the central safe circle.
- Optional `papirus` directory ships six individually snapped SVG sizes for
  Papirus-Dark and Papirus-Light. Use its installer to add the app-specific
  user-level overrides; other themes and existing external package files
  are left alone.

## Regeneration

```sh
python tools/app-icon/make_icon.py
python tools/app-icon/make_papirus.py
python tools/app-icon/verify_icon.py
```

Platform regeneration needs Python 3, Pillow and Inkscape. The Papirus
SVG generator uses Python only. Checked-in generated assets require none
of these tools at ordinary build time. Original vector artwork, MIT OR
Apache-2.0 like the project.
