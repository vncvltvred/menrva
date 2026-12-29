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

SNAP_ICON = "${SNAP}/usr/share/icons/hicolor/256x256/apps/menrva.png"
DESKTOP_KEY = re.compile(
    r"(?P<base>[A-Za-z0-9-]+)"
    r"(?:\[(?P<locale>[A-Za-z0-9]+(?:_[A-Za-z0-9]+)?"
    r"(?:\.[A-Za-z0-9_-]+)?(?:@[A-Za-z0-9_-]+)?)\])?"
)
DESKTOP_IDENTITY = {
    "Type": "Application", "Name": "Menrva", "Exec": "menrva %F",
    "Icon": "menrva", "StartupWMClass": "ProCraft",
}
SNAP_MAIN_KEYS = set(DESKTOP_IDENTITY) | {
    "Version", "GenericName", "Comment", "Terminal", "Actions", "MimeType",
    "Categories", "Keywords", "StartupNotify", "PrefersNonDefaultGPU",
    "SingleMainWindow", "TargetEnvironment", "TryExec", "DBusActivatable",
    "Hidden", "NoDisplay", "NotShowIn",
}
SNAP_LOCALIZED_KEYS = {"Name", "GenericName", "Comment", "Keywords"}


def desktop_for_snap(data):
    # This is the portable Menrva launcher's identity adapter, not a
    # general-purpose desktop-file normalizer. Preserve unrelated fields,
    # action groups, comments and translation values. Normalize CRLF to the
    # specified LF format, as the previous text reader/writer did.
    text = data.decode("utf-8").replace("\r\n", "\n")
    if "\0" in text:
        raise ValueError("NUL in desktop source")
    lines = text.split("\n")
    groups = {}
    group = None
    for i, line in enumerate(lines):
        if not line or line.startswith("#"):
            continue
        if line.startswith((" ", "\t")):
            raise ValueError("misplaced leading whitespace in desktop source")
        if any((ord(ch) < 32 and ch != "\t") or ord(ch) == 127 for ch in line):
            raise ValueError("control character in desktop source")
        if line.startswith("["):
            name = line[1:-1]
            if (not line.endswith("]") or not name or
                    any(not 32 <= ord(c) <= 126 or c in "[]" for c in name)):
                raise ValueError("malformed desktop group")
            if name in groups or (not groups and name != "Desktop Entry"):
                raise ValueError("duplicate or misplaced desktop group")
            group = name
            groups[group] = {}
            continue
        left, sep, right = line.partition("=")
        key = left.strip(" \t")
        if group is None or not sep or not key:
            raise ValueError("malformed or misplaced desktop key")
        if ((group == "Desktop Entry" or group.startswith("Desktop Action "))
                and not DESKTOP_KEY.fullmatch(key)):
            raise ValueError("malformed desktop key")
        if key in groups[group]:
            raise ValueError(f"duplicate desktop key in [{group}]: {key}")
        # Ignore horizontal space immediately around the delimiter, not
        # trailing value characters (which are significant for e.g. Icon).
        value = right.lstrip(" \t")
        groups[group][key] = (value, i)

    main = groups.get("Desktop Entry", {})
    for key, expected in DESKTOP_IDENTITY.items():
        if key not in main or main[key][0] != expected:
            raise ValueError(f"unexpected desktop source {key}")
    for key, expected in (("TryExec", "menrva"), ("DBusActivatable", "false")):
        # D-Bus activation could bypass the admitted Exec, and a stale
        # TryExec can hide this launcher. Neither is needed by the producer.
        if key in main and main[key][0] != expected:
            raise ValueError(f"unexpected desktop source {key}")
    # Menrva is an ordinary visible application, not a hidden MIME-only
    # handler or a desktop-specific launcher. Keep valid explicit false
    # flags and an empty exclusion list unchanged. Any allowlist changes
    # visibility's default to hidden, even if the list itself is empty.
    for key in ("Hidden", "NoDisplay"):
        if key in main and main[key][0] != "false":
            raise ValueError(f"unexpected desktop source {key}")
    if "OnlyShowIn" in main:
        raise ValueError("unexpected desktop source OnlyShowIn")
    if "NotShowIn" in main and main["NotShowIn"][0] != "":
        raise ValueError("unexpected desktop source NotShowIn")
    changes = {"Icon": SNAP_ICON, "StartupWMClass": "menrva_menrva"}
    for key, field in main.items():
        match = DESKTOP_KEY.fullmatch(key)
        base = match["base"]
        if match["locale"] is None:
            if key in SNAP_MAIN_KEYS:
                changes.setdefault(key, field[0])
            continue
        if (base in {"Type", "Exec", "StartupWMClass", "TryExec", "DBusActivatable",
                     "Hidden", "NoDisplay", "OnlyShowIn", "NotShowIn"}
                or base not in main):
            raise ValueError(f"invalid localized desktop key: {key}")
        if base == "Icon":
            if field[0] != DESKTOP_IDENTITY["Icon"]:
                raise ValueError(f"unstaged localized desktop icon: {key}")
            changes[key] = SNAP_ICON
        elif base in SNAP_LOCALIZED_KEYS:
            changes[key] = field[0]
    # snapd's desktop sanitizer admits exact key= prefixes. Its Exec
    # wrapper selection also requires the command to begin immediately
    # after '=', and its Icon path check requires a literal ${SNAP}/
    # prefix. Keep all previously admitted main values, removing only
    # the delimiter whitespace that would otherwise drop keys or %F.
    for key, value in changes.items():
        _, index = main[key]
        lines[index] = f"{key}={value}"
    return "\n".join(lines).encode("utf-8")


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
    # The admitted gzip stream may contain several valid members. The
    # tarfile streaming gzip adapter stops at the first member; GzipFile
    # (used by r:gz) preserves the same logical TAR stream as admission.
    with tarfile.open(archive,"r:gz") as tar:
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
    desktop.write_bytes(desktop_for_snap(desktop.read_bytes()))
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
