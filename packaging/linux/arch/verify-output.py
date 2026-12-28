#!/usr/bin/env python3
"""Verify the complete Arch binary package pair from its selected release recipe."""
import argparse
import os
from pathlib import Path
import re
import runpy
import subprocess

NAMES = ("menrva-bin", "menrva-webview-bin")
ARCH = "x86_64"
SUFFIXES = ("", ".Z", ".bz2", ".gz", ".lrz", ".lz4", ".lz", ".lzo", ".xz", ".zst")
PKGVER = r"[0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9]*"
PKGREL = r"[1-9][0-9]*(?:\.[0-9]+)?"
FIELDS = ("Name", "Version", "Architecture")


def assignment(text, variable):
    values = re.findall(rf"^{re.escape(variable)}[ \t]*=[ \t]*(.*)$", text, re.M)
    if len(values) != 1:
        raise ValueError(f"missing or ambiguous Arch recipe {variable}")
    return values[0].rstrip(" \t")


def expected_version(version, source, recipe, archive, checksums):
    # Use the selected tag's converter and literal template, not a later
    # package produced by makepkg or today's unrelated source checkout.
    converter = runpy.run_path(str(source / "prepare.py"))["pkgver"]
    pkgver = converter(version)
    if not re.fullmatch(PKGVER, pkgver):
        raise ValueError("unexpected selected Arch version")
    template_path = source / "PKGBUILD.in"
    template_bytes = template_path.read_bytes()
    template = template_bytes.decode("utf-8")
    rendered_bytes = recipe.read_bytes()
    rendered = rendered_bytes.decode("utf-8")
    # Independently bind the complete selected recipe to the admitted
    # release archive, not its builder-supplied checksum assignment.
    admission = runpy.run_path(str(source.parent / "release_input.py"))
    digest = admission["checksum"](checksums, archive)
    expected_name = f"menrva-{version}-linux-{ARCH}.tar.gz"
    if archive.name != expected_name:
        raise ValueError("unexpected selected source archive name")
    staged = recipe.parent / expected_name
    if staged.is_symlink() or not staged.is_file() or admission["digest"](staged) != digest:
        raise ValueError("staged Arch source differs from the selected archive")
    exact = template_bytes
    for key, value in ((b"@VERSION@", version), (b"@PKGVER@", pkgver), (b"@SHA256@", digest)):
        exact = exact.replace(key, value.encode("ascii"))
    if b"@" in exact or exact != rendered_bytes:
        raise ValueError("generated Arch recipe differs from the exact selected recipe")
    pkgrel = assignment(template, "pkgrel")
    if not re.fullmatch(PKGREL, pkgrel):
        raise ValueError("unexpected selected Arch release")
    static = {"pkgname": "('menrva-bin' 'menrva-webview-bin')",
              "arch": "('x86_64')", "pkgrel": pkgrel}
    for name, value in static.items():
        if assignment(template, name) != value or assignment(rendered, name) != value:
            raise ValueError(f"unexpected selected Arch recipe {name}")
    if assignment(template, "pkgver") != "@PKGVER@" or assignment(rendered, "pkgver") != pkgver:
        raise ValueError("generated Arch version differs from selected release")
    # None of the supported Menrva recipes declares an epoch.
    if any(re.search(r"^epoch[ \t]*=", text, re.M) for text in (template, rendered)):
        raise ValueError("unqualified Arch recipe epoch")
    return f"{pkgver}-{pkgrel}"


def package_header(path):
    # pacman itself queries the actual local file without importing it.
    # Fix the locale and disable color; reject missing, repeated or malformed
    # identity rows instead of trying to infer identity from the filename.
    report = subprocess.check_output(
        ["pacman", "--color", "never", "-Qip", "--", str(path)],
        env=dict(os.environ, LC_ALL="C"), encoding="utf-8",
    )
    fields = {}
    for line in report.split("\n"):
        key = re.match(r"^(Name|Version|Architecture)(?=[ \t:]|$)", line)
        if not key:
            continue
        name = key[1]
        row = re.fullmatch(rf"{name}[ \t]*:[ \t]*(\S+)[ \t]*", line)
        if not row or name in fields:
            raise ValueError(f"malformed or duplicate Arch package {name}")
        fields[name] = row[1]
    if fields.keys() != set(FIELDS):
        raise ValueError("incomplete Arch package header")
    return tuple(fields[field] for field in FIELDS)


def verify_packages(directory, expected):
    if not re.fullmatch(f"{PKGVER}-{PKGREL}", expected):
        raise ValueError("invalid expected Arch package version")
    # A detached signature is not a third package. Retain every documented
    # Arch compression suffix (and the uncompressed tar form).
    files = sorted(set(directory.glob("*.pkg.tar")) | set(directory.glob("*.pkg.tar.*")))
    files = [path for path in files if not path.name.endswith(".sig")]
    if len(files) != len(NAMES):
        raise ValueError("incomplete or unexpected Arch binary package pair")
    packages = {}
    for path in files:
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"non-regular Arch package: {path.name}")
        name, version, arch = package_header(path)
        if name not in NAMES or name in packages or (version, arch) != (expected, ARCH):
            raise ValueError(f"unexpected Arch package header: {path.name}")
        basename = f"{name}-{expected}-{ARCH}.pkg.tar"
        if path.name not in tuple(basename + suffix for suffix in SUFFIXES):
            raise ValueError(f"unexpected Arch package filename: {path.name}")
        packages[name] = path
    return tuple(packages[name] for name in NAMES)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    expect = commands.add_parser("expected")
    expect.add_argument("--version", required=True)
    expect.add_argument("--source", type=Path, required=True)
    expect.add_argument("--recipe", type=Path, required=True)
    expect.add_argument("--archive", type=Path, required=True)
    expect.add_argument("--checksums", type=Path, required=True)
    verify = commands.add_parser("verify")
    verify.add_argument("--version", required=True)
    verify.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()
    if args.command == "expected":
        print(expected_version(args.version, args.source, args.recipe, args.archive, args.checksums))
    else:
        for path in verify_packages(args.directory, args.version):
            print(path)


if __name__ == "__main__":
    main()
