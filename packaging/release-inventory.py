#!/usr/bin/env python3
"""Stage the exact release asset inventory from separately downloaded producers.

This is a custody/name/type, AppImage envelope and companion consistency
check, not package signing or native payload verification. Those remain
with the existing packaging steps. No artifact is executed here.
"""
import hashlib
import os
from pathlib import Path
import re
import runpy
import shutil
import stat
import struct
import sys
import tempfile


REQUIRED = {"release-apk", "release-desktop-windows-x64",
            "release-desktop-linux-x86_64"}
ALWAYS_OPTIONAL = "release-desktop-windows-arm64"
GATED = {
    "RELEASE_ALLOW_LINUX_ARM": "release-desktop-linux-aarch64",
    "RELEASE_ALLOW_MACOS": "release-desktop-macos-universal",
    "RELEASE_ALLOW_IPADOS": "release-ipados",
    "RELEASE_ALLOW_IPHONE_MINI": "release-iphone-mini",
}
LINUX_ARCHES = ("x86_64", "aarch64")
VERSION = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]{0,127}", re.ASCII)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def policy(environment, version, locator):
    allowed = REQUIRED | {ALWAYS_OPTIONAL}
    for key, producer in GATED.items():
        value = environment.get(key)
        require(value in ("true", "false"), f"missing/invalid producer gate {key}")
        if value == "true":
            allowed.add(producer)
    # The Linux packager already owns this rule (including non-nightly
    # beta/rc tags in the resolver's latest channel). Reuse it exactly.
    require(environment.get("PROCRAFT_APPIMAGE_PUBLIC_RELEASE") in ("true", "false"),
            "missing/invalid AppImage release gate")
    zsync = {arch for arch in LINUX_ARCHES if locator(version, arch, environment)}
    return allowed, zsync


def inventory(version, mini, allowed, zsync):
    require(VERSION.fullmatch(version) and VERSION.fullmatch(mini),
            "missing/unsafe release or verified Mini version")
    expected = {
        "release-apk": {f"menrva-{edition}-android-{abi}.apk"
                        for edition in (version, f"mini-{mini}")
                        for abi in ("arm64", "legacy-armeabi-v7a", "x86_64")},
        "release-desktop-macos-universal": {f"menrva-{version}-macos-universal.dmg"},
        "release-ipados": {f"menrva-{version}-ipados-unsigned.ipa"},
        "release-iphone-mini": {f"menrva-mini-{mini}-iphoneos-unsigned.ipa"},
    }
    for arch in ("x64", "arm64"):
        expected[f"release-desktop-windows-{arch}"] = {
            f"menrva-{version}-windows-{arch}{suffix}"
            for suffix in (".msi", "-portable.zip")}
    for arch in LINUX_ARCHES:
        suffixes = [".AppImage", ".deb", ".tar.gz"]
        if arch in zsync:
            suffixes.append(".AppImage.zsync")
        expected[f"release-desktop-linux-{arch}"] = {
            f"menrva-{version}-linux-{arch}{suffix}" for suffix in suffixes}
    return {name: files for name, files in expected.items() if name in allowed}


def plan(root, expected):
    require(stat.S_ISDIR(root.lstat().st_mode), "release inputs must be a real directory")
    bundles = {p.name: p for p in root.iterdir()}
    require(REQUIRED <= bundles.keys() <= expected.keys(),
            f"missing producers {sorted(REQUIRED - bundles.keys())!r}; "
            f"unknown/disabled producers {sorted(bundles.keys() - expected.keys())!r}")
    files = {}
    found = {}
    for name, folder in sorted(bundles.items()):
        require(stat.S_ISDIR(folder.lstat().st_mode), f"invalid producer directory {name!r}")
        found[name] = set()
        for src in folder.iterdir():
            require(src.name not in files,
                    f"duplicate asset {src.name!r} from {name!r} and {files.get(src.name)!r}")
            info = src.lstat()
            require(stat.S_ISREG(info.st_mode) and info.st_size > 0,
                    f"asset must be a nonempty regular file: {str(src)!r}")
            files[src.name] = src
            found[name].add(src.name)
    for name, actual in found.items():
        missing, unexpected = expected[name] - actual, actual - expected[name]
        require(not missing and not unexpected,
                f"{name} inventory mismatch: missing {sorted(missing)!r}; "
                f"unexpected {sorted(unexpected)!r}")
    return files, found


def stage(root, dist, expected, appimage):
    require(not os.path.lexists(dist), "release staging directory already exists")
    files, found = plan(root, expected)
    # Check the actual downloaded Type 2 envelope for every AppImage,
    # including private and nightly builds without a zsync companion. The
    # native producer's metadata command does not prove the filesystem
    # extent, and two consistently renamed files need not have the right
    # architecture. No downloaded image is executed.
    lengths = {}
    for name, image in sorted(files.items()):
        if not name.endswith(".AppImage"):
            continue
        arch = name.removesuffix(".AppImage").rsplit("-", 1)[1]
        try:
            lengths[name] = appimage["verify_image_layout"](image, arch)
        except (OSError, ValueError) as error:
            raise ValueError(f"{name}: {error}") from error
        print(f"Verified {name}: {arch} Type 2 ELF and bounded SquashFS extent")
    # Independently repeat the companion check on the downloaded pair.
    for name, sidecar in sorted(files.items()):
        if not name.endswith(".AppImage.zsync"):
            continue
        image = files.get(name.removesuffix(".zsync"))
        require(image is not None and image.parent == sidecar.parent,
                f"{name}: missing same-producer AppImage")
        try:
            appimage["verify_companion"](sidecar, image, lengths[image.name])
        except (OSError, ValueError) as error:
            raise ValueError(f"{name}: {error}") from error
    # No merged output before every bundle passes. Move exact bytes instead
    # of retaining another large copy on the usual same-filesystem runner.
    dist.mkdir()
    for name, src in sorted(files.items()):
        shutil.move(src, dist / name)
    for name, names in sorted(found.items()):
        print(f"- {name}: staged {len(names)} exact expected assets.")
    print(f"Validated producer inventory: {len(files)} nonempty assets before checksums.")


def self_test(appimage):
    locator = appimage["locator"]
    stable = "0.0.10-beta"
    nightly = stable + "-nightly.20261225.1"
    mini = "0.0.1-alpha"
    # Synthetic ELF/SquashFS envelope and legacy zsync controls, not
    # executable or mountable files. Two exact 2048-byte blocks per arch.
    # Freeze independently computed full-width rolling A/B and MD4 values.
    def carrier(arch):
        data = bytearray((bytes(range(256)) if arch == "x86_64"
                          else bytes(reversed(range(256)))) * 8
                         + (b"x" if arch == "x86_64" else b"y") * 2048)
        data[:256] = b"\0" * 256
        data[:16] = b"\x7fELF\x02\x01\x01\x00AI\x02\x00\x00\x00\x00\x00"
        struct.pack_into("<HHI", data, 16, 2 if arch == "x86_64" else 3,
                         62 if arch == "x86_64" else 183, 1)
        struct.pack_into("<QQ", data, 32, 64, 128)
        struct.pack_into("<6H", data, 52, 64, 56, 1, 64, 2, 0)
        struct.pack_into("<QQ", data, 216, 160, 16)
        struct.pack_into("<5I6H8Q", data, 256,
                         0x73717368, 8, 0, 131072, 0, 1, 17, 0, 1, 4, 0,
                         0, 3584, 3500, (1 << 64) - 1, 3100, 3300, 3400, (1 << 64) - 1)
        return bytes(data[:2048]), bytes(data[2048:])

    blocks = {arch: carrier(arch) for arch in LINUX_ARCHES}
    tables = {
        "x86_64": bytes.fromhex("83066a1b823c817580c653ccc455d82ee8f6c0d5"
                                "c000e000f3b20ba5cf00653e13fcf03f85bd0224"),
        "aarch64": bytes.fromhex("4780bd19cb64d3ed6e05f3e6f40b6bb03869819e"
                                 "c800e400883abf559f782baddd07ca92a9f45f6f"),
    }

    def control(image, data, arch):
        sha = hashlib.sha1(data, usedforsecurity=False).hexdigest()
        return (f"zsync: 0.6.2\nFilename: {image}\nMTime: Fri, 25 Dec 2026 00:00:00 +0000\n"
                f"Blocksize: 2048\nLength: {len(data)}\nHash-Lengths: 1,4,16\n"
                f"URL: {image}\nSHA-1: {sha}\n\n").encode("ascii") + tables[arch]

    # Independent miniature inventories, not generated by inventory().
    def fixture(root, v, p, zsync, optional):
        dirs = {
            "release-apk": [
                f"menrva-{v}-android-arm64.apk", f"menrva-{v}-android-legacy-armeabi-v7a.apk",
                f"menrva-{v}-android-x86_64.apk", f"menrva-mini-{p}-android-arm64.apk",
                f"menrva-mini-{p}-android-legacy-armeabi-v7a.apk",
                f"menrva-mini-{p}-android-x86_64.apk"],
            "release-desktop-windows-x64": [
                f"menrva-{v}-windows-x64.msi", f"menrva-{v}-windows-x64-portable.zip"],
            "release-desktop-linux-x86_64": [
                f"menrva-{v}-linux-x86_64.AppImage", f"menrva-{v}-linux-x86_64.deb",
                f"menrva-{v}-linux-x86_64.tar.gz"],
        }
        if optional:
            dirs.update({
                "release-desktop-windows-arm64": [
                    f"menrva-{v}-windows-arm64.msi", f"menrva-{v}-windows-arm64-portable.zip"],
                "release-desktop-linux-aarch64": [
                    f"menrva-{v}-linux-aarch64.AppImage", f"menrva-{v}-linux-aarch64.deb",
                    f"menrva-{v}-linux-aarch64.tar.gz"],
                "release-desktop-macos-universal": [f"menrva-{v}-macos-universal.dmg"],
                "release-ipados": [f"menrva-{v}-ipados-unsigned.ipa"],
                "release-iphone-mini": [f"menrva-mini-{p}-iphoneos-unsigned.ipa"],
            })
        if zsync:
            for arch in LINUX_ARCHES if optional else ("x86_64",):
                dirs[f"release-desktop-linux-{arch}"].append(f"menrva-{v}-linux-{arch}.AppImage.zsync")
        root.mkdir()
        payload = {}
        for producer, names in dirs.items():
            folder = root / producer
            folder.mkdir()
            for name in names:
                if name.endswith(".AppImage"):
                    arch = name.removesuffix(".AppImage").rsplit("-", 1)[1]
                    payload[name] = b"".join(blocks[arch])
                elif name.endswith(".AppImage.zsync"):
                    image = name.removesuffix(".zsync")
                    arch = image.removesuffix(".AppImage").rsplit("-", 1)[1]
                    payload[name] = control(image, payload[image], arch)
                else:
                    payload[name] = (producer + ":" + name).encode("ascii")
                (folder / name).write_bytes(payload[name])
        return payload

    def config(version, public=True, optional=True):
        setting = str(optional and public).lower()
        return {
            "GITHUB_ACTIONS": "true", "GITHUB_EVENT_NAME": "push", "GITHUB_REF_TYPE": "tag",
            "GITHUB_REF_NAME": "v" + version, "GITHUB_REF": "refs/tags/v" + version,
            "GITHUB_SERVER_URL": "https://github.com", "GITHUB_REPOSITORY": "actual-owner/fork",
            "PROCRAFT_APPIMAGE_PUBLIC_RELEASE": str(public and version == stable).lower(),
            "RELEASE_ALLOW_LINUX_ARM": setting, "RELEASE_ALLOW_MACOS": setting,
            "RELEASE_ALLOW_IPADOS": setting, "RELEASE_ALLOW_IPHONE_MINI": setting,
        }

    def spec(version, p, public=True, optional=True):
        allowed, zsync = policy(config(version, public, optional), version, locator)
        return inventory(version, p, allowed, zsync)

    with tempfile.TemporaryDirectory(prefix="menrva-release-inventory-") as temp:
        base = Path(temp)
        valid = (
            (stable, mini, True, True, True, 21),
            (stable, mini, True, True, False, 12),  # all optional jobs may be absent
            (stable, mini, False, False, False, 11),  # private, no update companions
            (nightly, mini + "-nightly.20261225.1", True, True, True, 19),
        )
        for i, (v, p, public, enabled, present, count) in enumerate(valid):
            root, dist = base / f"valid-{i}", base / f"dist-{i}"
            payload = fixture(root, v, p, public and v == stable, present)
            stage(root, dist, spec(v, p, public, enabled), appimage)
            assert len(payload) == count
            assert {f.name: f.read_bytes() for f in dist.iterdir()} == payload

        apk = "release-apk"
        win = "release-desktop-windows-x64"
        lin = "release-desktop-linux-x86_64"
        arm = "release-desktop-linux-aarch64"
        mac = "release-desktop-macos-universal"
        ipad = "release-ipados"
        full_name = f"menrva-{stable}-android-arm64.apk"
        side = f"menrva-{stable}-linux-x86_64.AppImage.zsync"
        dmg = f"menrva-{stable}-macos-universal.dmg"
        ipa = f"menrva-{stable}-ipados-unsigned.ipa"
        iphone = "release-iphone-mini"
        phone_ipa = f"menrva-mini-{mini}-iphoneos-unsigned.ipa"
        negative = (
            ("missing producer", lambda r: shutil.rmtree(r / win), "missing producers"),
            ("collision", lambda r: (r / win / full_name).write_bytes(b"collision"), "duplicate asset"),
            ("missing mandatory", lambda r: (r / apk / full_name).unlink(), "inventory mismatch"),
            ("stale version", lambda r: (r / apk / full_name).rename(r / apk / "menrva-0.0.9-android-arm64.apk"), "inventory mismatch"),
            ("legacy asset stem", lambda r: (r / apk / full_name).rename(r / apk / full_name.replace("menrva-", "procraft-", 1)), "inventory mismatch"),
            ("wrong Mini", lambda r: (r / apk / f"menrva-mini-{mini}-android-arm64.apk").rename(r / apk / "menrva-mini-1.2.3-android-arm64.apk"), "inventory mismatch"),
            ("swapped producer", lambda r: (r / apk / full_name).rename(r / win / full_name), "inventory mismatch"),
            ("missing eligible sidecar", lambda r: (r / lin / side).unlink(), "inventory mismatch"),
            ("ARM sidecar misplaced", lambda r: (r / arm / f"menrva-{stable}-linux-aarch64.AppImage.zsync").rename(r / lin / f"menrva-{stable}-linux-aarch64.AppImage.zsync"), "inventory mismatch"),
            ("empty DMG", lambda r: (r / mac / dmg).write_bytes(b""), "nonempty regular file"),
            ("signed IPA", lambda r: (r / ipad / ipa).rename(r / ipad / f"menrva-{stable}-ipados.ipa"), "inventory mismatch"),
            ("signed Mini IPA", lambda r: (r / iphone / phone_ipa).rename(r / iphone / f"menrva-mini-{mini}-iphoneos.ipa"), "inventory mismatch"),
            ("legacy Pocket IPA stem", lambda r: (r / iphone / phone_ipa).rename(r / iphone / f"menrva-pocket-{mini}-iphoneos-unsigned.ipa"), "inventory mismatch"),
            ("legacy Pocket APK stem", lambda r: (r / apk / f"menrva-mini-{mini}-android-arm64.apk").rename(r / apk / f"menrva-pocket-{mini}-android-arm64.apk"), "inventory mismatch"),
            ("wrong Mini IPA version", lambda r: (r / iphone / phone_ipa).rename(r / iphone / f"menrva-mini-{stable}-iphoneos-unsigned.ipa"), "inventory mismatch"),
            ("cross-edition IPA", lambda r: (r / iphone / phone_ipa).rename(r / ipad / phone_ipa), "inventory mismatch"),
            ("nested entry", lambda r: (r / apk / "nested").mkdir(), "nonempty regular file"),
            ("symlink asset", lambda r: (r / apk / "alias").symlink_to(r / apk / full_name), "nonempty regular file"),
            ("missing symlink", lambda r: (r / apk / "dangling").symlink_to(r / "absent"), "nonempty regular file"),
            ("symlink bundle", lambda r: (shutil.rmtree(r / mac), (r / mac).symlink_to(r / win)), "invalid producer directory"),
            ("unexpected checksum", lambda r: (r / apk / "SHA256SUMS.txt").write_bytes(b"foreign"), "inventory mismatch"),
            ("unknown producer", lambda r: (r / "release-foreign").mkdir(), "unknown/disabled producers"),
        )
        for i, (label, corrupt, reason) in enumerate(negative):
            root, dist = base / f"bad-{i}", base / f"bad-dist-{i}"
            fixture(root, stable, mini, True, True)
            corrupt(root)
            try:
                stage(root, dist, spec(stable, mini), appimage)
            except ValueError as error:
                assert reason in str(error), (label, error)
                assert not os.path.lexists(dist), label
            else:
                raise AssertionError("accepted " + label)

        # Even with the full correct inventory, these mismatches must fail
        # before a staging directory exists or any producer asset is moved.
        image_name = side.removesuffix(".zsync")
        arm_side = f"menrva-{stable}-linux-aarch64.AppImage.zsync"
        arm_image = arm_side.removesuffix(".zsync")

        def mutate(path):
            data = path.read_bytes()
            path.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))

        def bad_sha(path):
            data = path.read_bytes()
            digest = hashlib.sha1(b"".join(blocks["x86_64"]), usedforsecurity=False).hexdigest().encode()
            assert data.count(digest) == 1
            path.write_bytes(data.replace(digest, b"0" * 40, 1))

        mismatch = (
            ("changed payload, same length", lambda r: mutate(r / lin / image_name), "SHA-1 differs"),
            ("changed ARM payload", lambda r: mutate(r / arm / arm_image), "SHA-1 differs"),
            ("shortened payload", lambda r: (r / lin / image_name).write_bytes((r / lin / image_name).read_bytes()[:-1]), "length differs"),
            ("wrong declared digest", lambda r: bad_sha(r / lin / side), "SHA-1 differs"),
            ("wrong declared length", lambda r: (r / lin / side).write_bytes((r / lin / side).read_bytes().replace(b"Length: 4096", b"Length: 4097", 1)), "length differs"),
            ("truncated table", lambda r: (r / lin / side).write_bytes((r / lin / side).read_bytes()[:-1]), "table is truncated"),
            ("trailing table bytes", lambda r: (r / lin / side).write_bytes((r / lin / side).read_bytes() + b"x"), "table is truncated or oversized"),
            ("wrong relative URL", lambda r: (r / lin / side).write_bytes((r / lin / side).read_bytes().replace(b"URL: " + image_name.encode(), b"URL: other.AppImage", 1)), "filename or relative URL"),
            ("swapped same-name companion bytes", lambda r: (r / lin / side).write_bytes((r / arm / arm_side).read_bytes()), "filename or relative URL"),
        )
        def snapshot(root):
            return {p.relative_to(root): p.read_bytes() for p in root.rglob("*") if p.is_file()}
        for i, (label, corrupt, reason) in enumerate(mismatch):
            root, dist = base / f"pair-bad-{i}", base / f"pair-dist-{i}"
            fixture(root, stable, mini, True, True)
            corrupt(root)
            before = snapshot(root)
            try:
                stage(root, dist, spec(stable, mini), appimage)
            except ValueError as error:
                assert reason in str(error), (label, error)
                assert not os.path.lexists(dist) and snapshot(root) == before, label
            else:
                raise AssertionError("accepted " + label)

        # The old release gate admitted arbitrary nonempty private images,
        # and even a correctly recomputed companion for a swapped whole
        # architecture pair. The structural check runs before any move.
        def wrong_pair(root):
            data = b"".join(blocks["aarch64"])
            (root / lin / image_name).write_bytes(data)
            (root / lin / side).write_bytes(control(image_name, data, "aarch64"))

        def short_id_index(root):
            image = root / lin / image_name
            data = bytearray(image.read_bytes())
            # The one-ID fixture advertises 3584 bytes used. Even though
            # there is padding, one byte at that endpoint can't hold the
            # required eight-byte ID index.
            struct.pack_into("<Q", data, 256 + 48, 3583)
            image.write_bytes(data)

        def short_optional_index(root, name):
            image = root / lin / image_name
            data = bytearray(image.read_bytes())
            used = 3584
            if name == "fragment":
                struct.pack_into("<I", data, 256 + 16, 1)
                struct.pack_into("<Q", data, 256 + 80, used - 7)
            elif name == "export":
                struct.pack_into("<Q", data, 256 + 88, used - 7)
            else:
                assert name == "xattr ID"
                start = used - 23  # header fits; its required index does not
                struct.pack_into("<Q", data, 256 + 56, start)
                struct.pack_into("<QII", data, 256 + start, 3520, 1, 0)
            image.write_bytes(data)

        layout_mismatch = (
            ("swapped whole matching pair", True, True, wrong_pair, "architecture"),
            ("private wrong architecture", False, False,
             lambda r: (r / lin / image_name).write_bytes(b"".join(blocks["aarch64"])), "architecture"),
            ("private non-image bytes", False, False,
             lambda r: (r / lin / image_name).write_bytes(b"foreign"), "Type 2"),
            ("private runtime only", False, False,
             lambda r: (r / lin / image_name).write_bytes(b"".join(blocks["x86_64"])[:256]),
             "filesystem extent"),
            ("private truncated filesystem", False, False,
             lambda r: (r / lin / image_name).write_bytes(b"".join(blocks["x86_64"])[:512]),
             "SquashFS filesystem extent"),
            ("private short ID index", False, False, short_id_index, "ID index table"),
            ("public short ID index", True, False, short_id_index, "ID index table"),
            *(("short " + name + " index", public, False,
               lambda r, name=name: short_optional_index(r, name), name + " index table")
              for name in ("fragment", "export", "xattr ID") for public in (False, True)),
        )
        for i, (label, public, optional, corrupt, reason) in enumerate(layout_mismatch):
            root, dist = base / f"layout-bad-{i}", base / f"layout-dist-{i}"
            fixture(root, stable, mini, public, optional)
            corrupt(root)
            before = snapshot(root)
            try:
                stage(root, dist, spec(stable, mini, public, optional), appimage)
            except ValueError as error:
                assert reason in str(error), (label, error)
                assert not os.path.lexists(dist) and snapshot(root) == before, label
            else:
                raise AssertionError("accepted " + label)

        for i, (v, p, public, enabled, corrupt, reason) in enumerate((
            (nightly, mini + "-nightly.20261225.1", True, True,
             lambda r: (r / lin / f"menrva-{nightly}-linux-x86_64.AppImage.zsync").write_bytes(b"foreign"), "inventory mismatch"),
            (stable, mini, False, False,
             lambda r: (r / lin / side).write_bytes(b"foreign"), "inventory mismatch"),
            (stable, mini, True, False,
             lambda r: (r / mac).mkdir(), "unknown/disabled producers"),
            (stable, mini, False, False,
             lambda r: (r / arm).mkdir(), "unknown/disabled producers"),
        )):
            root, dist = base / f"gate-bad-{i}", base / f"gate-dist-{i}"
            fixture(root, v, p, public and v == stable, False)
            corrupt(root)
            try:
                stage(root, dist, spec(v, p, public, enabled), appimage)
            except ValueError as error:
                assert reason in str(error) and not os.path.lexists(dist), error
            else:
                raise AssertionError("accepted ineligible platform or companion")

        # Each Apple mobile edition may be enabled with the other disabled.
        for name,gate,filename in ((ipad,"RELEASE_ALLOW_IPADOS",ipa),(iphone,"RELEASE_ALLOW_IPHONE_MINI",phone_ipa)):
            root,dist=base/(name+"-only"),base/(name+"-dist")
            fixture(root,stable,mini,True,False)
            (root/name).mkdir();(root/name/filename).write_bytes(b"edition witness")
            env=config(stable,True,False);env[gate]="true"
            allowed,zsync=policy(env,stable,locator)
            stage(root,dist,inventory(stable,mini,allowed,zsync),appimage)
            assert (dist/filename).read_bytes()==b"edition witness"
        root,dist=base/"disabled-mini",base/"disabled-mini-dist"
        fixture(root,stable,mini,True,False)
        (root/iphone).mkdir();(root/iphone/phone_ipa).write_bytes(b"disabled")
        try: stage(root,dist,spec(stable,mini,True,False),appimage)
        except ValueError as error: assert "unknown/disabled producers" in str(error) and not dist.exists()
        else: raise AssertionError("accepted disabled Mini IPA")
        root, dist = base / "old-inputs", base / "existing-dist"
        fixture(root, stable, mini, True, False)
        dist.mkdir()
        (dist / "keep").write_bytes(b"old")
        try:
            stage(root, dist, spec(stable, mini), appimage)
        except ValueError as error:
            assert "already exists" in str(error)
            assert {f.name: f.read_bytes() for f in dist.iterdir()} == {"keep": b"old"}
        else:
            raise AssertionError("accepted existing destination")
    print("Release inventory: six valid and 37 existing refusal fixtures plus "
          f"{len(layout_mismatch)} AppImage envelope refusals passed "
          "(synthetic files only).")


def main():
    appimage = runpy.run_path(str(Path(__file__).with_name("linux") / "appimage-update.py"))
    if sys.argv[1:] == ["--self-test"]:
        self_test(appimage)
        return
    if len(sys.argv) != 3:
        raise SystemExit("usage: release-inventory.py --self-test | INPUTS DIST")
    version = os.environ["VERSION"]
    mini = os.environ["MINI_VERSION"]
    allowed, zsync = policy(os.environ, version, appimage["locator"])
    stage(Path(sys.argv[1]), Path(sys.argv[2]), inventory(version, mini, allowed, zsync), appimage)


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, ValueError) as error:
        raise SystemExit(str(error)) from error
