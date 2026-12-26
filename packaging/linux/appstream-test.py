#!/usr/bin/env python3
import argparse
from pathlib import Path
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import appstream as m

p = argparse.ArgumentParser()
p.add_argument("--native", action="store_true")
args = p.parse_args()
with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    desktop = root / "usr/share/applications/procraft.desktop"
    desktop.parent.mkdir(parents=True)
    desktop.write_text("[Desktop Entry]\nType=Application\nName=Menrva\nExec=menrva %F\nIcon=menrva\n")
    m.stage(root)
    paths = [
        (root / ("usr/share/metainfo/" + m.ID + ".metainfo.xml"), m.LEGACY),
        (root / ("usr/share/doc/procraft/" + m.ID + ".metainfo.xml"), m.MODERN),
    ]
    for path, launchable in paths:
        tree = ET.parse(path)
        assert tree.findtext("id") == m.ID
        assert tree.findtext("launchable") == launchable
        assert tree.findtext("provides/mediatype") == "application/x-procraft"
        assert tree.findtext("provides/binary") == "menrva"
        assert tree.findtext("project_license") == "MIT OR Apache-2.0"
        if args.native:
            subprocess.run(["appstreamcli", "validate", "--no-net", str(path)], check=True)
    assert len(list((root / "usr/share/metainfo").glob("*.xml"))) == 1
    assert m.render(False) == paths[1][0].read_bytes()
    assert m.render(True) == paths[0][0].read_bytes()
print("Menrva AppStream identity, launchable, MIME and exact variants passed.")
