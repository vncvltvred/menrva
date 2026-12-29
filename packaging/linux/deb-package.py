#!/usr/bin/env python3
"""Build and verify the exact Menrva Debian package before publishing it."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import tempfile

ARCHES = {"x86_64": "amd64", "aarch64": "arm64"}
PACKAGE = "procraft"  # Stable installed/upgrade identity, not the asset stem.
HOMEPAGE = "https://github.com/vncvltvred/menrva"
RECIPE_MODES = {
    "usr/bin/menrva": 0o755,
    "usr/bin/procraft": 0o755,
    "usr/lib/procraft/libprocraft_web_view.so": 0o644,
}
REQUIRED = set(RECIPE_MODES) | {
    "usr/share/applications/procraft.desktop",
    "usr/share/mime/packages/procraft.xml",
    "usr/share/doc/procraft/LICENSE-MIT",
    "usr/share/doc/procraft/LICENSE-APACHE",
    "usr/share/doc/procraft/NOTICE",
    "usr/share/doc/procraft/ATTRIBUTION.md",
    "usr/share/doc/procraft/papirus/README.md",
}
ICON_EDGES = (16, 24, 32, 48, 64, 128, 256, 512)
REQUIRED.update(f"usr/share/icons/hicolor/{edge}x{edge}/apps/{name}.png"
                for edge in ICON_EDGES for name in ("menrva", "procraft"))
SEMVER = re.compile(
    r"v?([0-9]+)(?:\.([0-9]+))?(?:\.([0-9]+))?"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?\Z"
)
CHUNK = 1024 * 1024


def check(condition, message):
    if not condition:
        raise ValueError(message)


def debian_version(version):
    # nFPM v2.47.0's semver schema uses Masterminds/semver v3.5.0
    # NewVersion (coercion enabled). It retains the original string when
    # parsing fails, including for invalid numeric prerelease identifiers.
    # The selected recipe has release 1 and no explicit epoch/metadata.
    match = SEMVER.fullmatch(version) if len(version.encode("utf-8")) <= 256 else None
    if match:
        parts = [int(value or "0") for value in match.groups()[:3]]
        pre, meta = match.groups()[3:]
        if (all(value <= 2**64 - 1 for value in parts)
                and not (pre and any(re.fullmatch(r"0[0-9]+", field)
                                    for field in pre.split(".")))):
            version = ".".join(str(value) for value in parts)
            if pre:
                version += "~" + pre
            if meta:
                version += "+" + meta
    return version + "-1"


def inventory(stage):
    usr = stage / "usr"
    check(stat.S_ISDIR(stage.lstat().st_mode) and stat.S_ISDIR(usr.lstat().st_mode),
          "Debian payload must be a real staged usr tree")
    directories = {"."}
    files = {}
    for path in [usr, *sorted(usr.rglob("*"))]:
        name = path.relative_to(stage).as_posix()
        info = path.lstat()
        if stat.S_ISDIR(info.st_mode):
            directories.add(name)
            continue
        check(stat.S_ISREG(info.st_mode), f"unsupported staged Debian member: {name}")
        sha = hashlib.sha256()
        md5 = hashlib.md5(usedforsecurity=False)  # Debian's package checksum format.
        size = 0
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(CHUNK), b""):
                size += len(chunk)
                sha.update(chunk)
                md5.update(chunk)
        check(size == info.st_size, f"staged Debian member changed: {name}")
        # The three explicit recipe modes override the source. The public
        # usr/share tree has already been normalized in the private stage:
        # do not qualify unreadable or group-writable resources.
        # https://www.debian.org/doc/debian-policy/ch-files.html#permissions-and-owners
        if name.startswith("usr/share/"):
            check(stat.S_IMODE(info.st_mode) == 0o644,
                  f"wrong staged public resource mode: {name}")
            mode = 0o644
        else:
            mode = RECIPE_MODES.get(name, stat.S_IMODE(info.st_mode) & ~0o002)
        files[name] = (size, sha.hexdigest(), md5.hexdigest(), mode)
    check(REQUIRED <= files.keys() and all(files[name][0] for name in REQUIRED),
          "missing or empty required staged Debian payload")
    for edge in ICON_EDGES:
        icon = f"usr/share/icons/hicolor/{edge}x{edge}/apps/"
        check(files[icon+"menrva.png"] == files[icon+"procraft.png"],
              "staged Debian compatibility icon differs")
    return directories, files


def header(package, version, arch):
    expected = {"package": PACKAGE, "version": debian_version(version),
                "architecture": ARCHES[arch], "homepage": HOMEPAGE}
    result = subprocess.run(
        ["dpkg-deb", "--field", str(package), "Package", "Version", "Architecture", "Homepage"],
        check=True, stdout=subprocess.PIPE, env=dict(os.environ, LC_ALL="C"),
    )
    found = {}
    for line in result.stdout.decode("utf-8").splitlines():
        key, sep, value = line.partition(":")
        key = key.lower()
        check(sep and key in expected and key not in found, "invalid Debian control identity")
        found[key] = value.strip(" \t")
    check(found == expected, f"Debian control identity mismatch: {found!r}")


def member_name(member):
    name = member.name
    if name.startswith("./"):
        name = name[2:]
    if name in ("", ".") and member.isdir():
        return "."
    if member.isdir():
        name = name.rstrip("/")
    check(name and not any(part in ("", ".", "..") for part in name.split("/")),
          f"unexpected Debian member path: {member.name!r}")
    return name


def sha_stream(stream):
    sha = hashlib.sha256()
    length = 0
    for data in iter(lambda: stream.read(CHUNK), b""):
        length += len(data)
        sha.update(data)
    return length, sha.hexdigest()


def tar_stream(package, option, consume):
    # No extraction into a filesystem and no maintainer scripts are run.
    # Drain the decompressor and check its actual exit status as well as
    # the logical tar member traversal.
    with subprocess.Popen(["dpkg-deb", option, str(package)], stdout=subprocess.PIPE) as process:
        assert process.stdout is not None
        with tarfile.open(fileobj=process.stdout, mode="r|", bufsize=CHUNK) as archive:
            consume(archive)
        while process.stdout.read(CHUNK):
            pass
        check(process.wait() == 0, f"dpkg-deb failed reading {option}")


def verify_data(package, expected):
    directories, files = expected

    def consume(archive):
        seen = set()
        for member in archive:
            name = member_name(member)
            check(name not in seen and (member.uid, member.gid) == (0, 0),
                  f"duplicate or incorrectly owned Debian member: {name}")
            seen.add(name)
            if member.isdir():
                check(name in directories, f"unexpected Debian directory: {name}")
                # This package has no group-writable or private data directories.
                # https://www.debian.org/doc/debian-policy/ch-files.html#permissions-and-owners
                check(member.mode & 0o7777 == 0o755,
                      f"wrong Debian directory mode: {name}")
                continue
            check(name in files and member.isfile() and not member.issparse(),
                  f"unexpected Debian file: {name}")
            size, digest, _, mode = files[name]
            check(member.size == size and member.mode & 0o7777 == mode,
                  f"Debian file size or mode mismatch: {name}")
            stream = archive.extractfile(member)
            check(stream is not None, f"missing Debian file data: {name}")
            with stream:
                check(sha_stream(stream) == (size, digest), f"Debian file bytes differ: {name}")
        check(((directories - {"."}) | files.keys()) <= seen, "incomplete Debian data archive")

    tar_stream(package, "--fsys-tarfile", consume)


def verify_control(package, expected, script):
    # Only the two selected maintainer scripts are declared in nfpm.yaml.
    # Check their installed bytes and modes without executing either.
    sums = {f"{data[2]}  {name}".encode("utf-8") for name, data in expected[1].items()}
    sums_size = sum(len(line) + 1 for line in sums)
    required = {"control", "md5sums", "postinst", "postrm"}

    def consume(archive):
        seen = set()
        for member in archive:
            name = member_name(member)
            check(name not in seen and (member.uid, member.gid) == (0, 0),
                  f"duplicate or incorrectly owned Debian control member: {name}")
            seen.add(name)
            if name == "." and member.isdir():
                check(member.mode & 0o7777 == 0o755, "wrong Debian control directory mode")
                continue
            check(name in required and member.isfile() and not member.issparse(),
                  f"unexpected Debian control file: {name}")
            if name == "control":
                check(member.mode & 0o7777 == 0o644, "wrong Debian control mode")
                continue  # The authoritative dpkg-deb field command validated it.
            stream = archive.extractfile(member)
            check(stream is not None, f"missing Debian control data: {name}")
            with stream:
                if name == "md5sums":
                    check(member.mode & 0o7777 == 0o644 and member.size == sums_size,
                          "wrong Debian checksum manifest mode or size")
                    data = stream.read(sums_size + 1)
                    lines = data.splitlines()
                    check(data.endswith(b"\n") and len(lines) == len(sums) and set(lines) == sums,
                          "Debian checksum manifest differs from staged files")
                else:
                    check(member.mode & 0o7777 == 0o755 and member.size == len(script)
                          and stream.read(len(script) + 1) == script,
                          f"Debian maintainer script differs: {name}")
        check(required <= seen, "incomplete Debian control archive")

    tar_stream(package, "--ctrl-tarfile", consume)


def destination(output):
    check(not output.is_symlink() and (not output.exists() or output.is_file()),
          "invalid Debian artifact destination")


def build(root, stage, config, output, version, arch):
    check(arch in ARCHES and output.name == f"menrva-{version}-linux-{arch}.deb"
          and not any(c in version for c in ("\0", "\r", "\n", "/")),
          "invalid Debian artifact identity")
    destination(output)
    expected = inventory(stage)
    script = (root / "packaging/linux/postinst.sh").read_bytes()
    # A successful packager exit is not an output receipt. Keep the previous
    # complete artifact until the fresh private package itself qualifies.
    with tempfile.TemporaryDirectory(prefix=".deb-", dir=output.parent) as temp:
        package = Path(temp) / output.name
        subprocess.run(["nfpm", "package", "-f", str(config), "-p", "deb", "-t", str(package)],
                       cwd=root, check=True)
        info = package.lstat()
        check(stat.S_ISREG(info.st_mode) and info.st_size > 0, "missing or invalid produced Debian file")
        header(package, version, arch)
        verify_data(package, expected)
        verify_control(package, expected, script)
        destination(output)
        package.chmod(0o644)
        os.replace(package, output)
    print(f"Verified Debian package identity, staged data and install/remove scripts: {output.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "stage", "config", "output"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--arch", required=True, choices=ARCHES)
    args = parser.parse_args()
    try:
        build(args.root, args.stage, args.config, args.output, args.version, args.arch)
    except (OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError) as error:
        print(f"Debian package qualification refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
