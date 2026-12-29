#!/usr/bin/env python3
"""Verify the complete Arch binary package pair from its selected release recipe."""
import argparse
import hashlib
import stat
import os
from pathlib import Path
import re
import runpy
import shutil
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


def package_receipt(path):
    """Capture bytes and regular-file identity, rejecting replacement during hashing."""
    def identity(info):
        return (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns,
                info.st_ctime_ns, info.st_uid, info.st_mode)
    digest = hashlib.sha256()
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        before = os.fstat(stream.fileno())
        if not stat.S_ISREG(before.st_mode):
            raise ValueError(f"non-regular Arch package: {path.name}")
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
        if identity(before) != identity(os.fstat(stream.fileno())) or identity(before) != identity(path.lstat()):
            raise ValueError(f"Arch package changed during receipt: {path.name}")
    return digest.hexdigest() + ":" + ":".join(map(str, identity(before)))


def verify_packages(directory, expected, receipts=False):
    if not re.fullmatch(f"{PKGVER}-{PKGREL}", expected):
        raise ValueError("invalid expected Arch package version")
    # A detached signature is not a third package. Retain every documented
    # Arch compression suffix (and the uncompressed tar form).
    files = sorted(set(directory.glob("*.pkg.tar")) | set(directory.glob("*.pkg.tar.*")))
    files = [path for path in files if not path.name.endswith(".sig")]
    if len(files) != len(NAMES):
        raise ValueError("incomplete or unexpected Arch binary package pair")
    packages = {}
    admitted = {}
    for path in files:
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"non-regular Arch package: {path.name}")
        receipt = package_receipt(path)
        name, version, arch = package_header(path)
        if package_receipt(path) != receipt:
            raise ValueError(f"Arch package changed during identity query: {path.name}")
        if name not in NAMES or name in packages or (version, arch) != (expected, ARCH):
            raise ValueError(f"unexpected Arch package header: {path.name}")
        basename = f"{name}-{expected}-{ARCH}.pkg.tar"
        if path.name not in tuple(basename + suffix for suffix in SUFFIXES):
            raise ValueError(f"unexpected Arch package filename: {path.name}")
        packages[name] = path
        admitted[name] = receipt
    return tuple((packages[name], admitted[name]) if receipts else packages[name] for name in NAMES)


def copy_exclusively(directory, paths):
    if not stat.S_ISDIR(directory.lstat().st_mode):
        raise ValueError("Arch copy destination is not a real directory")
    for source in paths:
        # The private native qualification directory is create-only. Do
        # not silently accept another writer's identical bytes at a name.
        fd = os.open(source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
                raise ValueError("Arch copy source is not a regular file")
            with (directory / source.name).open("xb") as target:
                shutil.copyfileobj(stream, target, 1024 * 1024)
                target.flush()
                os.fsync(target.fileno())


def artifact_receipt(directory, version, source):
    """Check the exact qualified artifact set without installing packages."""
    if not stat.S_ISDIR(directory.lstat().st_mode):
        raise ValueError("Arch artifact directory must be regular")
    pkgver = runpy.run_path(str(source / "prepare.py"))["pkgver"](version)
    pkgrel = assignment((source / "PKGBUILD.in").read_text(), "pkgrel")
    if not re.fullmatch(PKGVER, pkgver) or not re.fullmatch(PKGREL, pkgrel):
        raise ValueError("invalid selected Arch artifact version")
    expected = f"{pkgver}-{pkgrel}"
    files = set(path.name for path in directory.iterdir())
    manifest_names = {"SHA256SUMS.txt", "qualification.txt", "container-image.txt", "webview-dependencies.txt"}
    packages = sorted(files - manifest_names)
    if len(packages) != 2 or files != manifest_names.union(packages):
        raise ValueError("unexpected Arch artifact inventory")
    for role, name in zip(NAMES, packages):
        base = f"{role}-{expected}-{ARCH}.pkg.tar"
        if name not in tuple(base + suffix for suffix in SUFFIXES):
            raise ValueError("unexpected Arch artifact filename")
    identities = {}
    for name in sorted(files):
        owner = package_receipt(directory / name)
        if (directory / name).stat().st_size == 0:
            raise ValueError("empty Arch artifact")
        identities[name] = owner
    checksums = "".join(f"{identities[name].split(':')[0]}  {name}\n" for name in packages)
    if (directory / "SHA256SUMS.txt").read_text() != checksums:
        raise ValueError("Arch artifact checksum manifest mismatch")
    qualification = (f"Exact Arch package pair: {expected} ({ARCH}).\n"
                     "Native x86_64 Arch package install, optional library dependency closure and remove passed. GUI/upgrade not tested.\n")
    if (directory / "qualification.txt").read_text() != qualification:
        raise ValueError("Arch native qualification receipt mismatch")
    image = (directory / "container-image.txt").read_text()
    if not re.fullmatch(r"[^\s@]+@sha256:[0-9a-f]{64}\n", image):
        raise ValueError("invalid Arch container image receipt")
    if "not found" in (directory / "webview-dependencies.txt").read_text():
        raise ValueError("unresolved Arch webview dependency")
    if files != {path.name for path in directory.iterdir()} or any(
            package_receipt(directory / name) != owner for name, owner in identities.items()):
        raise ValueError("Arch artifact inventory changed during verification")
    # Compare across the container and host mount using names and byte
    # digests, not path or namespace-specific inode/ownership values.
    payload = "".join(f"{name}\t{identities[name].split(':')[0]}\n" for name in sorted(files))
    return hashlib.sha256(payload.encode("ascii")).hexdigest()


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
    verify.add_argument("--with-receipts", action="store_true")
    receipt = commands.add_parser("receipt")
    receipt.add_argument("paths", nargs="+", type=Path)
    artifacts = commands.add_parser("artifacts")
    artifacts.add_argument("--directory", type=Path, required=True)
    artifacts.add_argument("--version", required=True)
    artifacts.add_argument("--source", type=Path, required=True)
    artifacts.add_argument("--native-log", type=Path)
    copy = commands.add_parser("copy")
    copy.add_argument("--directory", type=Path, required=True)
    copy.add_argument("paths", nargs="+", type=Path)
    args = parser.parse_args()
    if args.command == "expected":
        print(expected_version(args.version, args.source, args.recipe, args.archive, args.checksums))
    elif args.command == "copy":
        copy_exclusively(args.directory, args.paths)
    elif args.command == "artifacts":
        observed = artifact_receipt(args.directory, args.version, args.source)
        if args.native_log is None:
            print("MENRVA_ARCH_ARTIFACT_RECEIPT=" + observed)
        else:
            lines = args.native_log.read_text().splitlines()
            marker = [line for line in lines if line.startswith("MENRVA_ARCH_ARTIFACT_RECEIPT=")]
            if marker != ["MENRVA_ARCH_ARTIFACT_RECEIPT=" + observed]:
                raise ValueError("Arch artifact receipt differs from native qualification")
            print("Verified exact native Arch artifact inventory.")
    elif args.command == "receipt":
        for path in args.paths:
            print(package_receipt(path))
    elif args.with_receipts:
        for path, owner in verify_packages(args.directory, args.version, receipts=True):
            print(f"{owner}\t{path}")
    else:
        for path in verify_packages(args.directory, args.version):
            print(path)


if __name__ == "__main__":
    main()
