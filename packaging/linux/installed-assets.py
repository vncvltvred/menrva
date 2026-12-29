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
    if kind not in ("rpm", "flatpak"):
        raise ValueError("unknown native asset mapping")
    share = "/usr/share" if kind == "rpm" else "/app/share"
    licenses = license_dir if kind == "rpm" else share + "/doc"
    if not re.fullmatch(r"/usr/share/[A-Za-z0-9_-]+(?:/[A-Za-z0-9_-]+)*", licenses) and kind == "rpm":
        raise ValueError("unexpected RPM license directory")
    icon_name = "menrva" if kind == "rpm" else ID
    files = {"share/mime/packages/procraft.xml": f"{share}/mime/packages/{ID}.xml"}
    for edge in EDGES:
        files[f"share/icons/hicolor/{edge}x{edge}/apps/menrva.png"] = f"{share}/icons/hicolor/{edge}x{edge}/apps/{icon_name}.png"
    for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"):
        files[f"share/doc/procraft/{name}"] = f"{licenses}/menrva/{name}"
    return files


def expected(version, arch, archive, sums, source, kind, license_dir="/usr/share/licenses"):
    # Current workflow's admission verifies the selected tag's own metadata.
    # Transformed desktop entries are intentionally not byte-compared here.
    identity = checksum(sums, archive)
    found = inspect(archive, version, arch, selected_source=source)
    files = mapping(kind, license_dir)
    modern = f"share/doc/procraft/{ID}.metainfo.xml"
    if modern in found:
        files[modern] = f"{'/usr' if kind == 'rpm' else '/app'}/share/metainfo/{ID}.metainfo.xml"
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
    p.add_argument("--format", choices=("rpm","flatpak"), required=True)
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
