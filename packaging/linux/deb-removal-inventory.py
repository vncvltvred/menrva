#!/usr/bin/env python3
"""Qualify every Debian payload leaf before installation and after removal."""
import os
from pathlib import Path
import runpy
import sys


def require(condition, message):
    if not condition:
        raise ValueError(message)


def absolute_payload(name):
    # No pathname normalization may hide a different installed member.
    require(name.startswith("/usr/") and not any(c in name for c in "\0\r\n")
            and not any(part in ("", ".", "..") for part in name[1:].split("/")),
            f"invalid Debian payload leaf: {name!r}")
    return name


def archive_leaves(package):
    deb = runpy.run_path(str(Path(__file__).with_name("deb-package.py")))
    leaves, seen = set(), set()

    def consume(archive):
        for member in archive:
            name = deb["member_name"](member)
            require(name not in seen, f"duplicate Debian package path: {name!r}")
            seen.add(name)
            if member.isdir():
                require(name in (".", "usr") or absolute_payload("/" + name),
                        "invalid Debian directory")
                continue
            # This recipe publishes regular files and directories only.
            require(member.isfile() and not member.issparse(),
                    f"unexpected Debian nonregular payload: {name!r}")
            leaves.add(absolute_payload("/" + name))
    deb["tar_stream"](package, "--fsys-tarfile", consume)
    require(leaves, "empty Debian payload")
    return leaves


def manifest(path):
    data = path.read_bytes()
    require(data.endswith(b"\n"), "incomplete Debian pathname manifest")
    names = data.decode("utf-8").split("\n")[:-1]
    require(all(names) and len(names) == len(set(names)), "empty/duplicate Debian manifest path")
    return names


def rooted(root, name):
    return root / name.lstrip("/")


def verify_installed(manifest_file, leaf_file, root=Path("/")):
    expected = {absolute_payload(n) for n in manifest(leaf_file)}
    installed = set()
    for name in manifest(manifest_file):
        if name in ("/.", "/", "/usr"):
            continue
        absolute_payload(name)
        path = rooted(root, name)
        if path.is_dir() and not path.is_symlink():
            continue
        require(os.path.lexists(path), f"installed Debian manifest path missing: {name}")
        installed.add(name)
    require(installed == expected, "installed Debian leaf inventory differs from archive")
    return installed


def verify_absent(leaf_file, root=Path("/")):
    for name in manifest(leaf_file):
        absolute_payload(name)
        require(not os.path.lexists(rooted(root, name)), f"package path retained: {name}")


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "archive":
        print("\n".join(sorted(archive_leaves(Path(sys.argv[2])))))
    elif len(sys.argv) == 4 and sys.argv[1] == "installed":
        verify_installed(Path(sys.argv[2]), Path(sys.argv[3]))
    elif len(sys.argv) == 3 and sys.argv[1] == "absent":
        verify_absent(Path(sys.argv[2]))
    else:
        raise ValueError("usage: deb-removal-inventory.py archive DEB | installed PATHS LEAVES | absent LEAVES")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, UnicodeError) as error:
        raise SystemExit(f"Debian removal qualification refused: {error}") from error
