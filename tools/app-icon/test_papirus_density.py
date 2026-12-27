"""Real GTK icon lookup at 32 logical px / 1x and 2x in an isolated icon directory.

The scoped fixture declares the relevant Papirus upstream directory metadata;
it does not claim the full user-installed theme or compositor was exercised.
Requires system Python PyGObject and GTK 3.
"""
from pathlib import Path
import subprocess
import tempfile
import sys
import gi
gi.require_version("Gtk","3.0")
from gi.repository import Gtk

root=Path(__file__).resolve().parents[2]/"assets/app-icon/papirus"
with tempfile.TemporaryDirectory(prefix="menrva-papirus-") as temporary:
    dest=Path(temporary)
    for _ in range(2):
        subprocess.run([sys.executable,str(root/"install.py"),"--dest",str(dest)],check=True)
    for name in ("Papirus-Dark","Papirus-Light"):
        (dest/name/"index.theme").write_text(f"""[Icon Theme]
Name={name}
Comment=Menrva isolated lookup fixture
Directories=16x16/apps,32x32/apps,64x64/apps
ScaledDirectories=32x32@2x/apps
[16x16/apps]
Size=16
Context=Applications
Type=Fixed
[32x32/apps]
Size=32
Context=Applications
Type=Fixed
[64x64/apps]
Size=64
Context=Applications
Type=Fixed
[32x32@2x/apps]
Size=32
Scale=2
Context=Applications
Type=Fixed
""")
        theme=Gtk.IconTheme.new()
        theme.set_search_path([str(dest)])
        theme.set_custom_theme(name)
        for size,scale,directory,asset in ((16,1,"16x16","16x16"),(32,1,"32x32","32x32"),(32,2,"32x32@2x","64x64")):
            info=theme.lookup_icon_for_scale("menrva",size,scale,Gtk.IconLookupFlags.FORCE_SIZE)
            assert info is not None
            expected=dest/name/directory/"apps/menrva.svg"
            assert Path(info.get_filename())==expected
            assert expected.read_bytes()==(root/name/asset/"apps/menrva.svg").read_bytes()
            pixbuf=info.load_icon()
            assert (pixbuf.get_width(),pixbuf.get_height())==(size*scale,size*scale)
            print(name,scale,directory,pixbuf.get_width(),pixbuf.get_height())
        # Never overwrite an unrelated icon or traverse an existing symbolic icon.
        target=dest/name/"32x32@2x/apps/menrva.svg"
        target.unlink()
        other=dest/"foreign.svg";other.write_text("not this icon")
        target.symlink_to(other)
        result=subprocess.run([sys.executable,str(root/"install.py"),"--dest",str(dest)],capture_output=True)
        assert result.returncode and target.is_symlink() and other.read_text()=="not this icon"
        target.unlink()
        target.write_bytes((root/name/"64x64/apps/menrva.svg").read_bytes())
