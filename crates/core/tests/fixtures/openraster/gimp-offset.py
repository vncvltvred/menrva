import os
from gi.repository import Gimp, Gio, Gegl
img = Gimp.Image.new_with_precision(16, 12, Gimp.ImageBaseType.RGB, Gimp.Precision.U8_NON_LINEAR)
def patch(name, side, x, y, color):
    layer = Gimp.Layer.new(img, name, side, side, Gimp.ImageType.RGBA_IMAGE, 100.0, Gimp.LayerMode.NORMAL)
    img.insert_layer(layer, None, 0)
    Gimp.context_set_foreground(Gegl.Color.new(color))
    layer.fill(Gimp.FillType.FOREGROUND)
    layer.set_offsets(x, y)
    layer.set_visible(True)
    return layer
patch("Rouge – étude", 6, 1, 1, "#ff0000")
top = patch("Blue test", 4, 8, 2, "#0000ff")
img.set_selected_layers([top])
result = Gio.File.new_for_path(os.environ["ORA_OUT"])
assert Gimp.file_save(Gimp.RunMode.NONINTERACTIVE, img, result, None)
