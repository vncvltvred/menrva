#!/usr/bin/env python3
"""Prepare an unsigned, private core24 Snap qualification recipe."""
import argparse
import json
import re
import shutil
import sys
import tarfile
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from release_input import checksum, inspect, digest, EDGES
from appstream import render, ID

ARCHES={"x86_64":("amd64","x86_64-linux-gnu"),"aarch64":("arm64","aarch64-linux-gnu")}
VERSION=re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-(?:beta|rc)(?:\.[0-9]+)?)?\Z")
PLUGS=["desktop","desktop-legacy","wayland","x11","opengl","audio-playback","home","network"]
PACKAGES=["libxkbcommon0","libxkbcommon-x11-0","libwayland-client0","libx11-6","libx11-xcb1",
          "libxcb1","libxcursor1","libxi6","libvulkan1","libegl1","libgl1","libdbus-1-3","zenity","xdg-utils",
          "curl","ffmpeg","poppler-utils"]

def recipe(version, arch):
    snap_arch, triplet=ARCHES[arch]
    return {"name":"menrva","base":"core24","version":version,"summary":"Menrva painting and colour studio",
            "description":"Native Menrva studio. This private baseline uses the actual release binary.",
            "grade":"devel","confinement":"strict","platforms":{snap_arch:{"build-on":[snap_arch],"build-for":[snap_arch]}},
            "apps":{"menrva":{"command":"bin/menrva","desktop":"usr/share/applications/menrva.desktop",
                            "plugs":PLUGS,"environment":{
                              "MENRVA_WINDOW_FLAVOUR":"snap",
                              "XDG_DATA_HOME":"$SNAP_USER_COMMON/.local/share",
                              "XDG_CONFIG_HOME":"$SNAP_USER_COMMON/.config",
                              "XDG_CACHE_HOME":"$SNAP_USER_COMMON/.cache",
                              "LD_LIBRARY_PATH":f"$SNAP/usr/lib/{triplet}:$SNAP/lib/{triplet}:$LD_LIBRARY_PATH",
                              "PATH":"$SNAP/usr/bin:$PATH"}}},
            "parts":{"menrva":{"plugin":"dump","source":"payload","stage-packages":PACKAGES}}}

def mapping():
    paths={"bin/menrva":"bin/menrva","share/applications/procraft.desktop":"usr/share/applications/menrva.desktop",
           "share/mime/packages/procraft.xml":"usr/share/mime/packages/menrva.xml"}
    paths.update({f"share/icons/hicolor/{e}x{e}/apps/menrva.png":f"usr/share/icons/hicolor/{e}x{e}/apps/menrva.png" for e in EDGES})
    paths.update({f"share/doc/procraft/{f}":f"usr/share/doc/menrva/{f}" for f in ("LICENSE-MIT","LICENSE-APACHE","NOTICE","ATTRIBUTION.md")})
    return paths

def prepare(version, arch, archive, sums, out):
    if not VERSION.fullmatch(version) or arch not in ARCHES: raise ValueError("invalid release identity")
    sha=checksum(sums,archive);inspect(archive,version,arch)
    if out.exists() or out.is_symlink():raise ValueError("destination must be new")
    wanted=mapping();prefix=f"menrva-{version}-linux-{arch}/"
    out.mkdir(parents=True)
    payload=out/"payload"; seen=set()
    with tarfile.open(archive,"r|gz") as tar:
        for member in tar:
            if not member.name.startswith(prefix):continue
            rel=member.name[len(prefix):]
            if rel not in wanted:continue
            if not member.isreg() or rel in seen:raise ValueError("invalid selected archive entry")
            seen.add(rel);target=payload/wanted[rel];target.parent.mkdir(parents=True,exist_ok=True)
            with target.open("xb") as f: shutil.copyfileobj(tar.extractfile(member),f)
            target.chmod(0o755 if rel=="bin/menrva" else 0o644)
    if seen!=set(wanted) or digest(archive)!=sha:raise ValueError("archive changed or selected files missing")
    desktop=payload/"usr/share/applications/menrva.desktop"
    s=desktop.read_text()
    if s.count("Exec=menrva %F")!=1 or s.count("Icon=menrva")!=1:raise ValueError("unexpected desktop source")
    desktop.write_text(s.replace("Icon=menrva", "Icon=${SNAP}/usr/share/icons/hicolor/256x256/apps/menrva.png").replace("StartupWMClass=ProCraft", "StartupWMClass=menrva_menrva"))
    # The unsigned private Snap intentionally uses snapd's own launcher ID mangling.
    # No desktop-file-ids assertion or store registration is made.
    metainfo=payload/"usr/share/metainfo"/(ID+".metainfo.xml")
    metainfo.parent.mkdir(parents=True)
    metainfo.write_bytes(render(False).replace((ID+".desktop").encode(),b"menrva.desktop"))
    (out/"snap").mkdir()
    (out/"snap/snapcraft.yaml").write_text(json.dumps(recipe(version,arch),indent=2)+"\n")
    (out/"source-receipt.json").write_text(json.dumps({"version":version,"arch":arch,"archive":archive.name,"sha256":sha},indent=2)+"\n")

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("--version",required=True);p.add_argument("--arch",choices=ARCHES,required=True)
    p.add_argument("--archive",type=Path,required=True);p.add_argument("--checksums",type=Path,required=True);p.add_argument("--out",type=Path,required=True)
    a=p.parse_args();prepare(a.version,a.arch,a.archive,a.checksums,a.out)
