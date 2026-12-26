#!/usr/bin/env python3
"""Stage legacy and modern launchable metadata from a single component source."""
import argparse
from pathlib import Path
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
ID = "hex.vncvltvred.menrva"
MODERN = ID + ".desktop"
LEGACY = "procraft.desktop"

def render(legacy):
    root = ET.parse(HERE / "menrva.metainfo.xml").getroot()
    launchable = root.findall("launchable")
    if root.tag != "component" or root.findtext("id") != ID or len(launchable) != 1:
        raise ValueError("invalid Menrva component identity")
    if launchable[0].attrib != {"type": "desktop-id"} or launchable[0].text != MODERN:
        raise ValueError("invalid modern desktop launchable")
    if legacy:
        launchable[0].text = LEGACY
    ET.indent(root, space="  ")
    return ET.tostring(root, encoding="utf-8", xml_declaration=True) + b"\n"

def stage(root):
    root = Path(root)
    desktop = root / "usr/share/applications" / LEGACY
    if not desktop.is_file():
        raise ValueError("missing staged legacy desktop entry")
    for relative, legacy in (
        ("usr/share/metainfo/" + ID + ".metainfo.xml", True),
        ("usr/share/doc/procraft/" + ID + ".metainfo.xml", False),
    ):
        output = root / relative
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(render(legacy))

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("stage", type=Path)
    stage(p.parse_args().stage)
