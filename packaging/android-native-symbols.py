#!/usr/bin/env python3
"""Verify the real packaged NativeWindows JNI exports in Menrva Android APKs.

Run after the six-APK identity/inventory gate. No build, download or change
to an APK. A single temporary copy is streamed per native entry, hashed and
deleted, reused by content hash across Full and Mini. readelf examines the
dynamic symbol table of the stripped, packaged ELF (not the Rust source or
a pre-strip object).
"""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile

PREFIX = "Java_hex_vncvltvred_menrva_canvas_NativeWindows_"
OLD_PREFIX = "Java_io_github_artcraftandroid_procraft_canvas_NativeWindows_"
REQUIRED = {PREFIX + name for name in ("acquire", "release")}
NATIVE = re.compile(r"lib/(arm64-v8a|armeabi-v7a|x86_64)/libmenrva_core\.so\Z")
MAX_CORE_BYTES = 512 << 20


def defined_function_exports(text):
    """Exactly dynamic FUNC definitions, global/weak and externally visible."""
    result = set()
    for line in text.splitlines():
        fields = line.split()
        if len(fields) < 8 or not fields[0].endswith(":") or not fields[0][:-1].isdigit():
            continue
        _, _, _, typ, binding, visibility, section, name = fields[:8]
        if typ not in ("FUNC", "IFUNC") or binding not in ("GLOBAL", "WEAK"):
            continue
        if visibility not in ("DEFAULT", "PROTECTED") or section == "UND":
            continue
        # A default-versioned name is visible to ordinary dlsym lookup. A
        # nondefault name is not; no symbol suffix matching is allowed.
        if "@@" in name:
            name = name.split("@@", 1)[0]
        result.add(name)
    return result


def check_exports(text):
    got = defined_function_exports(text)
    missing = REQUIRED - got
    stale = {name for name in got if name.startswith(OLD_PREFIX)}
    if missing or stale:
        raise ValueError(f"NativeWindows ABI mismatch: missing={sorted(missing)}, stale={sorted(stale)}")


def check_library(readelf, file):
    listing = subprocess.check_output([str(readelf), "--dyn-syms", "--wide", str(file)], text=True)
    check_exports(listing)


def inspect_apks(directory, readelf):
    seen = set()
    apks = sorted(Path(directory).glob("*.apk"))
    if not apks:
        raise ValueError("no APKs to verify")
    for path in apks:
        with zipfile.ZipFile(path) as archive:
            matches = [entry for entry in archive.infolist() if NATIVE.fullmatch(entry.filename)]
            if len(matches) != 1:
                raise ValueError(f"{path.name}: expected exactly one packaged Menrva core, found {len(matches)}")
            entry = matches[0]
            if not 0 < entry.file_size <= MAX_CORE_BYTES:
                raise ValueError(f"{path.name}: invalid native library size {entry.file_size}")
            with tempfile.TemporaryDirectory(prefix="menrva-jni-symbols-") as tmp:
                file = Path(tmp) / "core.so"
                digest = hashlib.sha256()
                total = 0
                with archive.open(entry) as source, file.open("xb") as target:
                    while chunk := source.read(1 << 20):
                        total += len(chunk)
                        if total > entry.file_size or total > MAX_CORE_BYTES:
                            raise ValueError(f"{path.name}: native library exceeded declared limit")
                        digest.update(chunk)
                        target.write(chunk)
                if total != entry.file_size:
                    raise ValueError(f"{path.name}: native library length mismatch")
                receipt = digest.hexdigest()
                if receipt not in seen:
                    check_library(readelf, file)
                    seen.add(receipt)
                print(f"{path.name} · {entry.filename} · JNI acquire/release verified · {receipt}")
    return len(apks), len(seen)


def self_test():
    ok = "\n".join(f"{i}: 0000000000001234 80 FUNC GLOBAL DEFAULT 12 {name}" for i, name in enumerate(sorted(REQUIRED), 1))
    check_exports(ok)
    for name in REQUIRED:
        try:
            check_exports(ok.replace("FUNC GLOBAL DEFAULT 12 " + name, "FUNC GLOBAL DEFAULT UND " + name))
        except ValueError:
            pass
        else:
            raise AssertionError("undefined JNI import was accepted")
    for listing in (
        ok.replace("FUNC GLOBAL", "OBJECT GLOBAL"),
        ok.replace(" DEFAULT ", " HIDDEN "),
        ok.replace("NativeWindows_", "OtherNativeWindows_"),
        ok + f"\n99: 1234 8 FUNC GLOBAL DEFAULT 12 {OLD_PREFIX}acquire",
    ):
        try:
            check_exports(listing)
        except ValueError:
            continue
        raise AssertionError("wrong JNI symbols accepted")
    check_exports(ok.replace(PREFIX + "release", PREFIX + "release@@MENRVA_1"))
    print("JNI export parser fixtures passed (synthetic readelf text only)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk_directory", nargs="?")
    parser.add_argument("--readelf", default=shutil.which("llvm-readelf") or shutil.which("readelf"))
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if not args.apk_directory or not args.readelf:
        parser.error("an APK directory and readelf/llvm-readelf are required")
    try:
        count, distinct = inspect_apks(args.apk_directory, args.readelf)
        print(f"Verified {count} packaged APKs ({distinct} distinct native ELF receipts)")
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error


if __name__ == "__main__":
    main()
