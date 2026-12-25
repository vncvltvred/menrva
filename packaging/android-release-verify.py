#!/usr/bin/env python3
"""Read the six actual APKs before the existing signature verification/upload.

No APK extraction or write, package metadata from Android SDK AAPT2, native
library bytes hashed as shipped. A paired build must still produce ordinary
single-ABI standalone APKs with the previous version/app-ID contract.
"""
import hashlib
import io
from pathlib import Path
import re
import subprocess
import sys
import zipfile

ABIS = (
    ("arm64-v8a", "arm64", 2),
    ("armeabi-v7a", "legacy-armeabi-v7a", 1),
    ("x86_64", "x86_64", 3),
)
FULL_ID = "io.github.artcraftandroid.procraft"
POCKET_ID = "io.github.artcraftandroid.procraftpocket"


def package_identity(badging):
    package = next((line for line in badging.splitlines() if line.startswith("package: ")), "")
    attrs = dict(re.findall(r"(\w+)='([^']*)'", package))
    return attrs.get("name"), attrs.get("versionCode"), attrs.get("versionName")


def native_digest(apk, abi):
    # Check the exact packaged JNI ABI set (including JNA), not only the
    # filename. Require a single nonempty ProCraft core for the wanted ABI.
    names = [item.filename for item in apk.infolist() if not item.is_dir()]
    native = [name for name in names if name.startswith("lib/")]
    seen_abis = {name.split("/")[1] for name in native if name.count("/") >= 2}
    if seen_abis != {abi}:
        raise ValueError(f"expected only {abi}, found {sorted(seen_abis)}")
    library = f"lib/{abi}/libprocraft_core.so"
    if native.count(library) != 1 or apk.getinfo(library).file_size == 0:
        raise ValueError("missing, empty or duplicate ProCraft core")
    with apk.open(library) as entry:
        return hashlib.file_digest(entry, "sha256").hexdigest()


def verify(root, aapt2, version, build, pocket, pocket_build):
    if not re.fullmatch(r"[0-9]+", build) or not re.fullmatch(r"[0-9]+", pocket_build):
        raise ValueError("base version codes must be decimal integers")
    expected = {}
    for abi, suffix, digit in ABIS:
        expected[f"procraft-{version}-android-{suffix}.apk"] = (abi, FULL_ID, str(int(build)*10+digit), version)
        expected[f"procraft-pocket-{pocket}-android-{suffix}.apk"] = (abi, POCKET_ID, str(int(pocket_build)*10+digit), pocket)
    files = {p.name: p for p in root.glob("*.apk") if p.is_file()}
    if set(files) != set(expected):
        raise ValueError(f"APK names differ; missing={sorted(set(expected)-set(files))}, unexpected={sorted(set(files)-set(expected))}")
    digests = {}
    for name, (abi, package, code, release) in expected.items():
        path = files[name]
        badging = subprocess.check_output([str(aapt2), "dump", "badging", str(path)], text=True)
        got = package_identity(badging)
        if got != (package, code, release):
            raise ValueError(f"{name}: actual manifest {got!r}, expected {(package,code,release)!r}")
        try:
            with zipfile.ZipFile(path) as apk:
                digest = native_digest(apk, abi)
        except (KeyError, ValueError, zipfile.BadZipFile) as error:
            raise ValueError(f"{name}: {error}") from error
        if abi in digests and digests[abi] != digest:
            raise ValueError(f"{name}: different packaged ProCraft core from the other edition for {abi}")
        digests[abi] = digest
        print(f"    {name} · {package} / {code} / {abi} · core SHA256 {digest}")


def self_test():
    assert package_identity("package: name='io.test' versionCode='9012' versionName='0.0.9-beta-nightly.20261225.1'\n") == ("io.test","9012","0.0.9-beta-nightly.20261225.1")
    assert package_identity("invalid") == (None,None,None)
    assert {901*10+digit for _,_,digit in ABIS} == {9011,9012,9013}
    assert {101*10+digit for _,_,digit in ABIS} == {1011,1012,1013}
    def fixture(abi, extra=None, data=b"synthetic core bytes"):
        out = io.BytesIO()
        with zipfile.ZipFile(out, "w") as z:
            z.writestr(f"lib/{abi}/libprocraft_core.so", data)
            if extra:
                z.writestr(extra,b"x")
        out.seek(0)
        return zipfile.ZipFile(out)
    with fixture("arm64-v8a") as z:
        assert native_digest(z,"arm64-v8a") == hashlib.sha256(b"synthetic core bytes").hexdigest()
    for archive, abi in [(fixture("x86_64"),"arm64-v8a"),
                         (fixture("arm64-v8a","lib/x86_64/libjnidispatch.so"),"arm64-v8a"),
                         (fixture("arm64-v8a",data=b""),"arm64-v8a")]:
        with archive:
            try:
                native_digest(archive,abi)
            except ValueError:
                continue
            raise AssertionError("wrong/empty native ABI fixture accepted")
    print("APK verification parser/ABI fixtures passed (synthetic ZIPs only)")


def main():
    if sys.argv[1:] == ["--self-test"]:
        self_test()
        return
    if len(sys.argv) != 7:
        raise SystemExit("usage: android-release-verify.py DIST AAPT2 VERSION BASE POCKET_VERSION POCKET_BASE")
    try:
        verify(Path(sys.argv[1]), Path(sys.argv[2]), *sys.argv[3:])
    except (OSError, ValueError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        raise SystemExit(str(error)) from error


if __name__ == "__main__":
    main()
