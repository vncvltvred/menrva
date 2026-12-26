Actual GIMP 3.0.4 batch exports. Generated locally from the accompanying
Python-Fu scripts (Gimp.file_save with .ora extension, isolated config).
The full-canvas witness has exact independent red/blue/transparent
rectangles, 16x12 canvas and both 16x12 layers. The offset witness is
retained unaltered as a negative: its exported merged preview was 11x6,
not the 16x12 image; its exported small layer PNGs were inconsistent
with the intended source. It must not be silently repaired or imported.

SHA256:
bf5b35577835a8e4131bbdc2cd5b0a07bb007c538cbea6a92856d7f9a88c4fab  gimp-3.0.4-full-canvas.ora
be95385692319ff9860e6cc354ccc47e17b7f2693fc89869d0785a1a35b8dc9e  gimp-3.0.4-offset-inconsistent.ora

The actual exporter omits the image version and produces sRGB/gAMA/cHRM,
eXIf (empty primary IFD, thumbnail IFD), bKGD, pHYs and tIME in PNGs.
These are independent files, not reconstructed ProCraft exports.
