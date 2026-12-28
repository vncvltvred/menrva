#!/usr/bin/env python3
"""Generate a local-only Flatpak recipe from one checksum-verified portable release."""
import argparse
import json
import re
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from release_input import checksum, inspect, digest, EDGES  # noqa: E402
from appstream import render, ID  # noqa: E402

RUNTIME = "org.freedesktop.Platform"
SDK = "org.freedesktop.Sdk"
BRANCH = "25.08"
ARGS = ["--share=ipc", "--socket=wayland", "--socket=fallback-x11", "--device=dri",
        "--socket=pulseaudio", "--share=network", "--env=MENRVA_WINDOW_FLAVOUR=modern"]
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-(?:beta|rc)(?:\.[0-9]+)?)?\Z")

def desktop_identity_command():
    desktop = f"/app/share/applications/{ID}.desktop"
    # Only the main Desktop Entry owns the launcher identity; action groups
    # can have independent icons. Refuse duplicate or missing main keys.
    awk = r"""/^[[:space:]]*\[/ { main = ($0 ~ /^[[:space:]]*\[Desktop Entry\][[:space:]]*$/) }
main && /^[[:space:]]*Icon[[:space:]]*=/ {
    icons++; if ($0 !~ /^[[:space:]]*Icon[[:space:]]*=[[:space:]]*menrva[[:space:]]*$/) bad=1
    print "Icon=" id; next
}
main && /^[[:space:]]*StartupWMClass[[:space:]]*=/ { classes++; print "StartupWMClass=" id; next }
{ print }
END { if (bad || icons != 1 || classes != 1) exit 1 }"""
    return (f"tmp=$(mktemp {desktop}.XXXXXXXX); "
            f"""if awk -v id={ID} '{awk}' {desktop} > "$tmp"; then """
            f"""chmod 0644 "$tmp" && mv -f "$tmp" {desktop}; """
            """else rm -f "$tmp"; exit 1; fi""")


def recipe(archive, sha):
    commands = [
        "install -Dm755 bin/menrva /app/bin/menrva",
        f"install -Dm644 share/applications/procraft.desktop /app/share/applications/{ID}.desktop",
        desktop_identity_command(),
        f"install -Dm644 share/mime/packages/procraft.xml /app/share/mime/packages/{ID}.xml",
        f"install -Dm644 {ID}.metainfo.xml /app/share/metainfo/{ID}.metainfo.xml",
    ]
    for edge in EDGES:
        commands.append(f"install -Dm644 share/icons/hicolor/{edge}x{edge}/apps/menrva.png /app/share/icons/hicolor/{edge}x{edge}/apps/{ID}.png")
    for f in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"):
        commands.append(f"install -Dm644 share/doc/procraft/{f} /app/share/doc/menrva/{f}")
    return {
        "id": ID, "runtime": RUNTIME, "runtime-version": BRANCH, "sdk": SDK,
        "command": "menrva", "finish-args": ARGS,
        "modules": [{
            "name": "menrva", "buildsystem": "simple", "build-commands": commands,
            "sources": [
                {"type": "archive", "path": archive.name, "sha256": sha, "strip-components": 1},
                {"type": "file", "path": ID + ".metainfo.xml"},
            ],
        }],
    }

def prepare(version, arch, archive, sums, out):
    if not VERSION.fullmatch(version):
        raise ValueError("expected stable/beta/rc release version")
    archive = archive.resolve(strict=True)
    sha = checksum(sums, archive)
    inspect(archive, version, arch)
    if out.exists() or out.is_symlink():
        raise ValueError("recipe destination must not exist")
    out.mkdir(parents=True)
    local = out / archive.name
    # The caller supplies an authorized artifact. Copy it once and verify exact bytes again.
    shutil.copyfile(archive, local)
    if digest(local) != sha:
        raise ValueError("local archive copy failed integrity check")
    (out / (ID + ".metainfo.xml")).write_bytes(render(False))
    manifest = recipe(local, sha)
    (out / (ID + ".json")).write_text(json.dumps(manifest, indent=2) + "\n")
    (out / "source-receipt.json").write_text(json.dumps({"version": version, "arch": arch, "archive": local.name, "sha256": sha}, indent=2)+"\n")

if __name__ == "__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--version", required=True); p.add_argument("--arch", choices=["x86_64","aarch64"], required=True)
    p.add_argument("--archive",type=Path,required=True);p.add_argument("--checksums",type=Path,required=True);p.add_argument("--out",type=Path,required=True)
    a=p.parse_args();prepare(a.version,a.arch,a.archive,a.checksums,a.out)
