#!/usr/bin/env python3
"""Retain exact portable-source digests of unchanged native package assets."""
import argparse
import hashlib
import re
import stat
import tarfile
from pathlib import Path

from release_input import checksum, digest, inspect, EDGES, ID, ARCH


def mapping(kind, license_dir="/usr/share/licenses"):
    if kind not in ("rpm", "flatpak", "arch-main", "arch-webview"):
        raise ValueError("unknown native asset mapping")
    if kind == "arch-webview":
        files = {"lib/procraft/libprocraft_web_view.so": "/usr/lib/menrva/libprocraft_web_view.so"}
        for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"):
            files[f"share/doc/procraft/{name}"] = f"/usr/share/licenses/menrva-webview-bin/{name}"
        return files
    share = "/app/share" if kind == "flatpak" else "/usr/share"
    licenses = license_dir if kind == "rpm" else (share + "/licenses" if kind == "arch-main" else share + "/doc")
    if not re.fullmatch(r"/usr/share/[A-Za-z0-9_-]+(?:/[A-Za-z0-9_-]+)*", licenses) and kind == "rpm":
        raise ValueError("unexpected RPM license directory")
    icon_name = ID if kind == "flatpak" else "menrva"
    files = {"share/mime/packages/procraft.xml": f"{share}/mime/packages/{ID}.xml"}
    for edge in EDGES:
        files[f"share/icons/hicolor/{edge}x{edge}/apps/menrva.png"] = f"{share}/icons/hicolor/{edge}x{edge}/apps/{icon_name}.png"
    owner = "menrva-bin" if kind == "arch-main" else "menrva"
    for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"):
        files[f"share/doc/procraft/{name}"] = f"{licenses}/{owner}/{name}"
    if kind == "arch-main":
        files["bin/menrva"] = "/usr/bin/menrva"
    return files


def expected(version, arch, archive, sums, source, kind, license_dir="/usr/share/licenses"):
    # Current workflow's admission verifies the selected tag's own metadata.
    # Transformed desktop entries are intentionally not byte-compared here.
    identity = checksum(sums, archive)
    found = inspect(archive, version, arch, selected_source=source)
    files = mapping(kind, license_dir)
    modern = f"share/doc/procraft/{ID}.metainfo.xml"
    if modern in found and kind != "arch-webview":
        files[modern] = f"{'/app' if kind == 'flatpak' else '/usr'}/share/metainfo/{ID}.metainfo.xml"
    if kind == "arch-main":
        # The selected recipe copies the entire admitted Papirus subtree intact.
        prefix = "share/doc/procraft/papirus/"
        for name in found:
            if name.startswith(prefix):
                files[name] = "/usr/share/doc/menrva/papirus/" + name[len(prefix):]
    result = {}
    prefix = f"menrva-{version}-linux-{arch}/"
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            if not member.name.startswith(prefix):
                continue
            name = member.name[len(prefix):]
            if name not in files:
                continue
            dest = files[name]
            if dest in result or not member.isreg() or member.size == 0:
                raise ValueError("invalid native resource member: " + name)
            h = hashlib.sha256()
            with tar.extractfile(member) as stream:
                for block in iter(lambda: stream.read(1024*1024), b""):
                    h.update(block)
            result[dest] = h.hexdigest()
    if result.keys() != set(files.values()) or digest(archive) != identity:
        raise ValueError("missing native resources or changed release archive")
    return result


def verify(installed_root, entries):
    for destination, sha in entries.items():
        path = installed_root / destination.lstrip("/")
        info = path.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_size == 0 or digest(path) != sha:
            raise ValueError("installed native resource differs: " + destination)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--version", required=True)
    p.add_argument("--arch", required=True, choices=ARCH)
    for name in ("archive", "checksums", "selected-source"):
        p.add_argument("--"+name, required=True, type=Path)
    p.add_argument("--format", choices=("rpm","flatpak","arch-main","arch-webview"), required=True)
    p.add_argument("--license-dir", default="/usr/share/licenses")
    p.add_argument("--verify-installed-root", type=Path)
    a = p.parse_args()
    entries = expected(a.version, a.arch, a.archive, a.checksums, a.selected_source,
                       a.format, a.license_dir)
    if a.verify_installed_root is not None:
        verify(a.verify_installed_root, entries)
    print("".join(f"{sha}  {path}\n" for path, sha in sorted(entries.items())), end="")


if __name__ == "__main__":
    main()
