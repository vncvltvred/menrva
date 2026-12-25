#!/usr/bin/env python3
"""Exact generated Quick Look cache receipt. Cache is optional, never a source
or release artifact. Cold producer remains stock_quick_looks unchanged."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import re
import struct
import subprocess
import sys
import zipfile
import zlib

SCHEMA = 1
ROOTS = (
    "Cargo.toml", "Cargo.lock", ".cargo", ".gitattributes", "rust-toolchain", "rust-toolchain.toml",
    "crates", "assets", "plugins", "android", "ios", "desktop/Cargo.toml",
    "desktop/web-view/Cargo.toml", "tools/stock-preview-cache.py",
)
PNG_NAME = re.compile(r"(?:0|[1-9][0-9]*)/(?:0|[1-9][0-9]*)/QuickLook/Thumbnail\.png\Z")
KEY_RE = re.compile(r"[0-9a-f]{16}\Z")
SHA_RE = re.compile(r"[0-9a-f]{64}\Z")
MAX_ARCHIVE = 2 << 30
MAX_PNG = 64 << 20

def sha_file(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"not a regular file: {path}")
    h = hashlib.sha256()
    with path.open("rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()

def source_digest():
    # Paths AND bytes are bound; renames, build scripts and new source/assets
    # invalidate the key. Include nonignored new files for a local audit too.
    listing = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others",
                                       "--exclude-standard", "--", *ROOTS])
    entries = sorted(set(p for p in listing.split(b"\0") if p))
    if not entries:
        raise ValueError("empty source manifest")
    h = hashlib.sha256()
    for raw in entries:
        p = Path(os.fsdecode(raw))
        h.update(len(raw).to_bytes(8, "big"))
        h.update(raw)
        h.update(bytes.fromhex(sha_file(p)))
    return h.hexdigest(), len(entries)

def environment_digest():
    # This job runs on Ubuntu. Bind the installed package set, not simply
    # the runner image label; an apt security update can change Mesa/Vulkan.
    packages = subprocess.check_output(["dpkg-query", "-W", "-f=${Package}\t${Version}\t${Architecture}\n"])
    packages = b"\n".join(sorted(packages.splitlines()))
    fields = {k: os.environ.get(k, "") for k in (
        "ImageOS", "ImageVersion", "RUST_VERSION", "PROCRAFT_APP_VERSION",
        "WGPU_BACKEND", "WGPU_POWER_PREF", "VK_ICD_FILENAMES", "VK_DRIVER_FILES",
        "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_INCREMENTAL",
    )}
    if not all(fields[k] for k in ("ImageOS", "ImageVersion", "RUST_VERSION", "PROCRAFT_APP_VERSION")):
        raise ValueError("missing runner image/toolchain/application version")
    fields["machine"] = platform.machine()
    fields["kernel"] = platform.release()
    # Software Vulkan can choose a different SIMD path on different hosted CPUs.
    cpu = Path("/proc/cpuinfo").read_text(encoding="ascii").split("\n\n", 1)[0]
    fields["cpu"] = sorted(line.strip() for line in cpu.splitlines() if line.split(":", 1)[0].strip() in ("vendor_id", "cpu family", "model", "model name", "stepping", "flags"))
    if not fields["cpu"]:
        raise ValueError("missing CPU rendering identity")
    fields["package_sha256"] = hashlib.sha256(packages).hexdigest()
    return hashlib.sha256(json.dumps(fields, sort_keys=True, separators=(",", ":")).encode()).hexdigest()

def png_ok(data):
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return False
    at, first, idat = 8, True, False
    while at + 12 <= len(data):
        n = int.from_bytes(data[at:at+4], "big")
        kind = data[at+4:at+8]
        end = at + n + 12
        if end > len(data):
            return False
        payload = data[at+8:at+8+n]
        crc = int.from_bytes(data[end-4:end], "big")
        if zlib.crc32(kind+payload) & 0xffffffff != crc:
            return False
        if first:
            if kind != b"IHDR" or n != 13:
                return False
            w, h = struct.unpack(">II", payload[:8])
            if not 0 < w <= 16384 or not 0 < h <= 16384:
                return False
        elif kind == b"IHDR":
            return False
        if kind == b"IDAT":
            idat = True
        if kind == b"IEND":
            return idat and n == 0 and end == len(data)
        at, first = end, False
    return False

def inspect(file):
    """Read every entry, verifying ZIP CRC and PNG chunk CRC; no extraction."""
    with zipfile.ZipFile(file) as z:
        entries = z.infolist()
        if len(entries)>100000 or sum(i.file_size for i in entries)>MAX_ARCHIVE:
            raise ValueError("stock preview archive exceeds aggregate limit")
        names = set()
        preview_key = None
        count = 0
        for info in entries:
            name = info.filename
            if name in names or info.flag_bits & 1 or info.is_dir():
                raise ValueError("duplicate, encrypted or non-file cache entry")
            names.add(name)
            limit = 16 if name == "preview-key" else MAX_PNG
            if not 0 < info.file_size <= limit:
                raise ValueError("invalid cache entry size")
            data = z.read(info)  # ZIP CRC checked on full read
            if name == "preview-key":
                preview_key = data.decode("ascii")
                if not KEY_RE.fullmatch(preview_key):
                    raise ValueError("malformed native preview-key")
            else:
                if not PNG_NAME.fullmatch(name) or not png_ok(data):
                    raise ValueError(f"invalid stock preview entry: {name}")
                count += 1
        if preview_key is None or count == 0:
            raise ValueError("missing key or empty stock preview pack")
        return {"preview_key": preview_key, "count": count}

def receipt(archive, key):
    if not SHA_RE.fullmatch(key):
        raise ValueError("invalid input identity")
    if archive.is_symlink() or not archive.is_file() or not 0 < archive.stat().st_size <= MAX_ARCHIVE:
        raise ValueError("invalid archive size or path")
    result = inspect(archive)
    return {"schema": SCHEMA, "input_key": key, "sha256": sha_file(archive),
            "archive_bytes": archive.stat().st_size, **result}

def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("key")
    for command in ("record", "verify"):
        p = sub.add_parser(command)
        p.add_argument("directory", type=Path)
        p.add_argument("key")
        if command == "record":
            p.add_argument("expected_count", type=int)
    sub.add_parser("selftest")
    args = parser.parse_args()
    if args.command == "selftest":
        def chunk(kind, data):
            return len(data).to_bytes(4, "big")+kind+data+(zlib.crc32(kind+data)&0xffffffff).to_bytes(4,"big")
        png = (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",1,1,8,6,0,0,0))
               +chunk(b"IDAT",zlib.compress(b"\x00\x00\x00\x00\xff"))+chunk(b"IEND",b""))
        def pack(name, pixels):
            b=io.BytesIO()
            with zipfile.ZipFile(b,"w") as z:
                z.writestr("preview-key","1"*16)
                z.writestr(name,pixels)
            b.seek(0)
            return b
        assert inspect(pack("0/0/QuickLook/Thumbnail.png",png)) == {"preview_key":"1"*16,"count":1}
        for name,b in [("../bad.png",png),("0/0/QuickLook/Thumbnail.png",png[:-1])]:
            try:
                inspect(pack(name,b))
            except ValueError:
                pass
            else:
                raise AssertionError("malformed cache not rejected")
        print("stock preview validation self-test passed")
        return
    if args.command == "key":
        source, count = source_digest()
        environment = environment_digest()
        h = hashlib.sha256(f"stock-preview-v{SCHEMA}:{source}:{environment}".encode()).hexdigest()
        print(h)
        print(f"preview inputs: {count} files; source={source}; environment={environment}", file=sys.stderr)
        return
    archive = args.directory / "quick-look.zip"
    manifest = args.directory / "receipt.json"
    actual = receipt(archive, args.key)
    if args.command == "record":
        if actual["count"] != args.expected_count:
            raise ValueError("pack count differs from actual producer report")
        manifest.write_text(json.dumps(actual, sort_keys=True)+"\n", encoding="ascii")
    else:
        if manifest.is_symlink() or not manifest.is_file() or not 0 < manifest.stat().st_size < 4096:
            raise ValueError("missing/bad cache receipt")
        expected = json.loads(manifest.read_text(encoding="ascii"))
        if actual != expected:
            raise ValueError("cache receipt mismatch")
    print(json.dumps(actual, sort_keys=True))

if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, UnicodeError, zipfile.BadZipFile, RuntimeError) as err:
        print(f"stock previews: {err}", file=sys.stderr)
        sys.exit(1)
