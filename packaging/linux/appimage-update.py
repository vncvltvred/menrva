#!/usr/bin/env python3
"""AppImage metadata/custody for public GitHub latest-channel release builds only.
The project's actual release resolver owns eligibility; beta/rc tags currently
share its non-nightly latest channel. No release classification is changed.

No network calls, signing, downloads, publishing, updater installation or application
launch. The runtime readback is the newly built native AppImage metadata command.
"""
import hashlib
import io
import os
from pathlib import Path
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile


ARCHES = {"x86_64": 62, "aarch64": 183}
PUBLIC = "PROCRAFT_APPIMAGE_PUBLIC_RELEASE"
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]{0,127}", re.ASCII)
OWNER = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9]|-(?=[A-Za-z0-9])){0,38}", re.ASCII)
REPOSITORY = re.compile(r"[A-Za-z0-9_.-]{1,100}", re.ASCII)
HEADER_LIMIT = 65536


def require(ok, message):
    if not ok:
        raise ValueError(message)


def artifact(version, arch):
    require(arch in ARCHES and NAME.fullmatch(version) is not None,
            "unsafe AppImage version or architecture")
    return f"menrva-{version}-linux-{arch}.AppImage"


def repo_parts(environment):
    parts = environment.get("GITHUB_REPOSITORY", "").split("/")
    require(len(parts) == 2 and OWNER.fullmatch(parts[0]) is not None
            and REPOSITORY.fullmatch(parts[1]) is not None
            and parts[1] not in (".", ".."),
            "public latest-channel AppImage requires a bounded GitHub owner/repository")
    return parts


def locator(version, arch, environment):
    artifact(version, arch)
    if (environment.get("GITHUB_ACTIONS") != "true"
        or environment.get(PUBLIC) != "true"
        or environment.get("GITHUB_EVENT_NAME") != "push"
        or environment.get("GITHUB_REF_TYPE") != "tag"
        # The workflow supplies PUBLIC only after the actual resolver accepts
        # a non-prerelease, non-nightly release. Do not infer SemVer stability.
        or "-nightly." in version):
        return ""
    require(environment.get("GITHUB_SERVER_URL") == "https://github.com",
            "AppImage GitHub Releases transport is only enabled for github.com")
    require(environment.get("GITHUB_REF_NAME") == "v" + version
            and environment.get("GITHUB_REF") == "refs/tags/v" + version,
            "public latest-channel AppImage version does not match the actual tag")
    owner, repo = repo_parts(environment)
    return f"gh-releases-zsync|{owner}|{repo}|latest|menrva-*-linux-{arch}.AppImage.zsync"


def desktop_fields(version, arch, environment):
    update = locator(version, arch, environment)
    lines = ["X-AppImage-Name=Menrva", f"X-AppImage-Version={version}",
             f"X-AppImage-Arch={arch}"]
    if update:
        owner, repo = repo_parts(environment)
        url = f"https://github.com/{owner}/{repo}"
        lines += ["X-AppImage-Homepage=" + url, "X-AppImage-UpdateURL=" + url]
    return "\n".join(lines)


def fresh(dist, version, arch):
    name = artifact(version, arch)
    for path in (dist / name, dist / (name + ".zsync")):
        require(not os.path.lexists(path),
                f"refusing stale AppImage output: {path.name}; use a fresh DIST or move the old output")


def regular(path):
    meta = path.lstat()
    require(stat.S_ISREG(meta.st_mode) and meta.st_size > 0,
            f"{path.name} must be a nonempty regular file, not a symlink")
    return meta.st_size


def verify_image_layout(image, arch):
    """Non-executing Type 2 ELF/SquashFS envelope check, not member decoding."""
    length = regular(image)
    with image.open("rb") as stream:
        head = stream.read(64)
        require(arch in ARCHES and len(head) == 64
                and head[:7] == b"\x7fELF\x02\x01\x01" and head[8:11] == b"AI\x02"
                and struct.unpack_from("<HHI", head, 16)
                in ((2, ARCHES[arch], 1), (3, ARCHES[arch], 1)),
                "output is not a native little-endian 64-bit Type 2 AppImage of the expected architecture")
        phoff, shoff = struct.unpack_from("<QQ", head, 32)
        ehsize, phentsize, phnum, shentsize, shnum = struct.unpack_from("<5H", head, 52)
        table_end = shoff + shentsize * shnum
        require(ehsize == 64 and shoff >= ehsize and shentsize == 64 and shnum > 0
                and table_end <= length, "invalid AppImage ELF section table")
        stream.seek(table_end - shentsize)
        last = stream.read(shentsize)
        require(len(last) == shentsize, "truncated AppImage ELF section table")
        section_offset, section_size = struct.unpack_from("<QQ", last, 24)
        # Type 2 runtime read_elf64() locates the filesystem at the greater
        # of the end of its section table and end of its last ELF section.
        offset = max(table_end, section_offset + section_size)
        require(phoff >= ehsize and phentsize == 56 and phnum > 0
                and phoff + phentsize * phnum <= offset
                and offset <= length - 96, "missing or truncated AppImage filesystem extent")
        stream.seek(offset)
        superblock = stream.read(96)
        require(len(superblock) == 96 and superblock[:4] == b"hsqs"
                and struct.unpack_from("<HH", superblock, 28) == (4, 0),
                "AppImage has no SquashFS 4.0 superblock at the runtime offset")
        inodes = struct.unpack_from("<I", superblock, 4)[0]
        block_size, fragments = struct.unpack_from("<II", superblock, 12)
        block_log = struct.unpack_from("<H", superblock, 22)[0]
        ids = struct.unpack_from("<H", superblock, 26)[0]
        used = struct.unpack_from("<Q", superblock, 40)[0]
        id_table, xattr_id_table, inode_table, directory_table, fragment_table, lookup_table = (
            struct.unpack_from("<6Q", superblock, 48)
        )
        # mksquashfs may pad the image, so enforce the declared filesystem
        # extent within the file rather than assuming it reaches exact EOF.
        require(96 < used <= length - offset,
                "AppImage SquashFS filesystem extent exceeds output or is empty")
        require(inodes > 0 and ids > 0 and 12 <= block_log <= 20
                and block_size == 1 << block_log
                and all(96 <= table < used for table in (id_table, inode_table, directory_table)),
                "invalid AppImage SquashFS superblock geometry")
        # Each ID is 4 bytes; an 8192-byte metadata block holds up to
        # 2048 IDs. The index has one 64-bit offset per metadata block.
        # Its whole uncompressed extent must fit within bytes_used, not
        # just within the padded file after the filesystem.
        id_index_bytes = 8 * ((ids + 2047) // 2048)
        require(id_table + id_index_bytes <= used,
                "AppImage SquashFS ID index table exceeds filesystem extent")

        # The optional uncompressed index tables use the same 8192-byte
        # metadata blocks and 64-bit offsets. Fragment entries are 16 bytes,
        # export inode references are 8 bytes. Zero fragments consume no
        # index; the absent export/xattr table sentinel is all ones.
        absent = (1 << 64) - 1
        if fragments:
            fragment_index_bytes = 8 * ((fragments + 511) // 512)
            require(96 <= fragment_table and fragment_table + fragment_index_bytes <= used,
                    "AppImage SquashFS fragment index table exceeds filesystem extent")
        if lookup_table != absent:
            lookup_index_bytes = 8 * ((inodes + 1023) // 1024)
            require(96 <= lookup_table and lookup_table + lookup_index_bytes <= used,
                    "AppImage SquashFS export index table exceeds filesystem extent")
        if xattr_id_table != absent:
            # A distinct 16-byte header contains the xattr data offset and
            # the number of 16-byte xattr IDs. Read only that bounded header.
            require(96 <= xattr_id_table and xattr_id_table + 16 <= used,
                    "AppImage SquashFS xattr ID header exceeds filesystem extent")
            stream.seek(offset + xattr_id_table)
            xattr_header = stream.read(16)
            require(len(xattr_header) == 16, "truncated AppImage SquashFS xattr ID header")
            xattr_table, xattr_ids = struct.unpack_from("<QI", xattr_header)
            require(96 <= xattr_table < xattr_id_table and xattr_ids > 0,
                    "invalid AppImage SquashFS xattr ID header")
            xattr_index_bytes = 8 * ((xattr_ids + 511) // 512)
            require(xattr_id_table + 16 + xattr_index_bytes <= used,
                    "AppImage SquashFS xattr ID index table exceeds filesystem extent")
    return length


def read_digest(path):
    # zsync 0.6's SHA-1 is the whole-file consistency field, not authentication.
    # The release's separate SHA256SUMS.txt continues to be generated as before.
    h = hashlib.sha1(usedforsecurity=False)
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def bounded_int(value, limit):
    require(value.isascii() and value.isdecimal() and 1 <= len(value) <= 20,
            "invalid zsync numeric field")
    result = int(value)
    require(0 < result <= limit, "zsync numeric field outside supported bounds")
    return result


def verify_header(stream, control_size, image_name, image_length, sha1):
    """Legacy zsyncmake 0.6 plain-file header + exact block-table extent."""
    fields = {}
    header_size = 0
    allowed = {"zsync", "Filename", "MTime", "Blocksize", "Length",
               "Hash-Lengths", "URL", "SHA-1"}
    while True:
        line = stream.readline(4097)
        header_size += len(line)
        require(0 < len(line) <= 4096 and header_size <= HEADER_LIMIT
                and line.endswith(b"\n"), "unterminated or oversized zsync header")
        if line == b"\n":
            break
        key, sep, value = line[:-1].decode("ascii").partition(": ")
        require(sep == ": " and key in allowed and key not in fields
                and value and all(32 <= ord(c) <= 126 for c in value),
                "unexpected or duplicate zsync header field")
        fields[key] = value
    require(next(iter(fields), None) == "zsync"
            and re.fullmatch(r"0\.6(?:\.[0-9]{1,3})?", fields.get("zsync", "")),
            "expected legacy zsyncmake 0.6 control")
    require(fields.get("Filename") == image_name and fields.get("URL") == image_name,
            "zsync filename or relative URL is not the exact AppImage")
    length = bounded_int(fields.get("Length", ""), (1 << 63) - 1)
    require(length == image_length, "zsync length differs from final AppImage")
    declared = fields.get("SHA-1", "")
    require(re.fullmatch(r"[0-9A-Fa-f]{40}", declared) and declared.lower() == sha1,
            "zsync whole-file SHA-1 differs from final AppImage")
    block = bounded_int(fields.get("Blocksize", ""), 1 << 24)
    require(block & (block - 1) == 0, "zsync block size must be a power of two")
    match = re.fullmatch(r"([12]),([234]),([1-9]|1[0-6])", fields.get("Hash-Lengths", ""))
    require(match is not None, "unsupported zsync checksum widths")
    remaining = ((length + block - 1) // block) * (int(match[2]) + int(match[3]))
    require(remaining > 0 and control_size == header_size + remaining,
            "zsync control checksum table is truncated or oversized")


def verify_companion(path, image, image_length):
    control_size = regular(path)
    digest = read_digest(image)
    with path.open("rb") as stream:
        verify_header(stream, control_size, image.name, image_length, digest)
    print(f"Verified {path.name}: exact relative name, byte length {image_length}, SHA-1 {digest}, complete block table")


def verify(dist, version, arch, environment):
    expected = locator(version, arch, environment)
    image = dist / artifact(version, arch)
    sidecar = image.with_name(image.name + ".zsync")
    length = verify_image_layout(image, arch)
    print(f"Verified {image.name}: {arch} Type 2 ELF and bounded SquashFS extent")
    # Never allow the calling shell to substitute another image or launch the
    # payload through a pre-existing extraction/run override. This command
    # is handled by the embedded runtime before mounting/executing AppRun.
    child_env = dict(environment)
    for key in ("APPIMAGE", "APPDIR", "ARGV0", "TARGET_APPIMAGE", "APPIMAGE_EXTRACT_AND_RUN"):
        child_env.pop(key, None)
    output = subprocess.run([str(image.resolve()), "--appimage-updateinformation"],
                            env=child_env, check=True, stdout=subprocess.PIPE,
                            timeout=30).stdout
    require(output == expected.encode("ascii") + b"\n",
            "native AppImage updateinformation readback disagrees with release gate")
    if expected:
        verify_companion(sidecar, image, length)
        print(f"Verified embedded public latest-channel update locator: {expected}")
    else:
        require(not os.path.lexists(sidecar), "ineligible AppImage unexpectedly has a .zsync")
        print("Verified no embedded updater locator or .zsync for this build")



def image_layout_test():
    from unittest.mock import patch

    def fixture(arch, section_after_table, padding):
        # Synthetic structural carrier only; it is not a mountable SquashFS
        # or executable ELF. Both runtime-offset branches are independent.
        offset = 320 if section_after_table else 256
        raw = bytearray(offset + 256 + padding)
        raw[:16] = b"\x7fELF\x02\x01\x01\x00AI\x02\x00\x00\x00\x00\x00"
        struct.pack_into("<HHI", raw, 16, 2, 62 if arch == "x86_64" else 183, 1)
        struct.pack_into("<QQ", raw, 32, 64, 128)
        struct.pack_into("<6H", raw, 52, 64, 56, 1, 64, 2, 0)
        struct.pack_into("<QQ", raw, 192 + 24, 288 if section_after_table else 96, 32)
        struct.pack_into("<5I6H8Q", raw, offset,
                         0x73717368, 3, 0, 131072, 0, 1, 17, 0, 1, 4, 0,
                         0, 256, 224, (1 << 64) - 1, 96, 160, 192, (1 << 64) - 1)
        return bytes(raw), offset

    def change(raw, format, offset, value):
        result = bytearray(raw)
        struct.pack_into(format, result, offset, value)
        return bytes(result)

    with tempfile.TemporaryDirectory(prefix="menrva-appimage-layout-") as temp:
        dist = Path(temp)
        cases = 0
        for arch in ARCHES:
            image = dist / artifact("1.2.3", arch)
            for later in (False, True):
                for padding in (0, 32):
                    raw, _ = fixture(arch, later, padding)
                    image.write_bytes(raw)
                    assert verify_image_layout(image, arch) == len(raw)
                    cases += 1
            raw, offset = fixture(arch, False, 0)
            image.write_bytes(raw)
            # The actual native verifier must still consume its metadata
            # command after a structurally valid file, but not execute a
            # malformed carrier. The runtime call alone is mocked here.
            response = subprocess.CompletedProcess([], 0, stdout=b"\n")
            with patch.object(subprocess, "run", return_value=response) as runtime:
                verify(dist, "1.2.3", arch, {})
                runtime.assert_called_once()
                assert runtime.call_args.args[0] == [str(image.resolve()), "--appimage-updateinformation"]
            cases += 1
            negatives = (
                (raw[:20], "native little-endian"),
                (change(raw, "<H", 18, 183 if arch == "x86_64" else 62), "architecture"),
                (change(raw, "3s", 8, b"AI\x01"), "Type 2"),
                (change(raw, "B", 5, 2), "little-endian"),
                (change(raw, "<H", 16, 1), "native little-endian"),
                (change(raw, "<Q", 40, len(raw)), "section table"),
                (change(raw, "<H", 58, 32), "section table"),
                (change(raw, "<H", 60, 0), "section table"),
                (change(raw, "<H", 56, 0), "filesystem extent"),
                (change(raw, "<Q", 192 + 32, len(raw)), "filesystem extent"),
                (raw[:offset + 95], "filesystem extent"),
                (change(raw, "4s", offset, b"abcd"), "SquashFS 4.0"),
                (change(raw, "<H", offset + 28, 3), "SquashFS 4.0"),
                (change(raw, "<Q", offset + 40, 96), "SquashFS filesystem extent"),
                (raw[:-1], "SquashFS filesystem extent"),
                (change(raw, "<H", offset + 22, 16), "superblock geometry"),
                (change(raw, "<I", offset + 4, 0), "superblock geometry"),
                (change(raw, "<Q", offset + 64, 256), "superblock geometry"),
                (change(raw, "<H", offset + 26, 0), "superblock geometry"),
                (change(raw, "<Q", offset + 48, 255), "ID index table"),
            )
            for broken, reason in negatives:
                image.write_bytes(broken)
                with patch.object(subprocess, "run") as runtime:
                    try:
                        verify(dist, "1.2.3", arch, {})
                    except ValueError as error:
                        assert reason in str(error), error
                    else:
                        raise AssertionError("invalid AppImage layout accepted")
                    runtime.assert_not_called()
                cases += 1

            # The metadata block count is rounded up, not the number of
            # inodes, data blocks or raw ID bytes. Independent threshold
            # witnesses include the maximum on-disk 16-bit ID count.
            for ids, index_bytes in ((1, 8), (2048, 8), (2049, 16), (4096, 16),
                                      (4097, 24), (65535, 256)):
                padded, offset = fixture(arch, True, 512)
                used = 512
                padded = change(padded, "<Q", offset + 40, used)
                padded = change(padded, "<I", offset + 4, 65535)
                padded = change(padded, "<H", offset + 26, ids)
                # Exact end at the declared filesystem boundary is valid.
                exact = change(padded, "<Q", offset + 48, used - index_bytes)
                image.write_bytes(exact)
                assert verify_image_layout(image, arch) == len(exact)
                cases += 1
                # Physical padding contains the missing byte, but is not
                # part of this declared filesystem.
                overrun = change(exact, "<Q", offset + 48, used - index_bytes + 1)
                image.write_bytes(overrun)
                with patch.object(subprocess, "run") as runtime:
                    try:
                        verify(dist, "1.2.3", arch, {})
                    except ValueError as error:
                        assert "ID index table" in str(error), error
                    else:
                        raise AssertionError("overrunning SquashFS ID index accepted")
                    runtime.assert_not_called()
                cases += 1

            def refuse_optional(broken, reason):
                image.write_bytes(broken)
                with patch.object(subprocess, "run") as runtime:
                    try:
                        verify(dist, "1.2.3", arch, {})
                    except ValueError as error:
                        assert reason in str(error), error
                    else:
                        raise AssertionError("invalid optional SquashFS index accepted")
                    runtime.assert_not_called()

            # These table-size controls are independent of the filesystem
            # data block size and ID count. Only table envelopes are tested,
            # not the pointed-to compressed metadata.
            padded, offset = fixture(arch, True, 512)
            used = 512
            padded = change(padded, "<Q", offset + 40, used)
            absent = (1 << 64) - 1
            image.write_bytes(change(padded, "<Q", offset + 80, absent))
            assert verify_image_layout(image, arch) == len(padded)  # no fragments
            cases += 1
            for name, count_field, table_field, counts in (
                ("fragment", 16, 80, ((1, 8), (512, 8), (513, 16), (1024, 16), (1025, 24))),
                ("export", 4, 88, ((1, 8), (1024, 8), (1025, 16), (2048, 16), (2049, 24))),
            ):
                reason = name + " index table"
                for count, index_bytes in counts:
                    present = change(padded, "<I", offset + count_field, count)
                    exact = change(present, "<Q", offset + table_field, used - index_bytes)
                    image.write_bytes(exact)
                    assert verify_image_layout(image, arch) == len(exact)
                    # One byte short even with real physical padding.
                    refuse_optional(change(exact, "<Q", offset + table_field,
                                           used - index_bytes + 1), reason)
                    cases += 2
                for invalid in (0, 95, used, absent - 1):
                    refuse_optional(change(present, "<Q", offset + table_field, invalid), reason)
                    cases += 1
                huge = change(present, "<I", offset + count_field, 0xffffffff)
                refuse_optional(change(huge, "<Q", offset + table_field, 256), reason)
                cases += 1
            # Nonzero fragments cannot use the absent-table sentinel.
            refuse_optional(change(change(padded, "<I", offset + 16, 1),
                                   "<Q", offset + 80, absent), "fragment index table")
            cases += 1

            def xattrs(start, count, data_start=240):
                present = bytearray(change(padded, "<Q", offset + 56, start))
                struct.pack_into("<QII", present, offset + start, data_start, count, 0)
                return bytes(present)

            for count, index_bytes in ((1, 8), (512, 8), (513, 16), (1024, 16), (1025, 24)):
                start = used - 16 - index_bytes
                exact = xattrs(start, count)
                image.write_bytes(exact)
                assert verify_image_layout(image, arch) == len(exact)
                refuse_optional(xattrs(start + 1, count), "xattr ID index table")
                cases += 2
            for invalid in (0, 95, used - 15, used, absent - 1):
                refuse_optional(change(padded, "<Q", offset + 56, invalid), "xattr ID header")
                cases += 1
            for malformed, reason in (
                (xattrs(400, 0), "invalid AppImage SquashFS xattr ID header"),
                (xattrs(400, 1, 95), "invalid AppImage SquashFS xattr ID header"),
                (xattrs(400, 1, 400), "invalid AppImage SquashFS xattr ID header"),
                (xattrs(400, 1, used), "invalid AppImage SquashFS xattr ID header"),
                (xattrs(400, 0xffffffff), "xattr ID index table"),
            ):
                refuse_optional(malformed, reason)
                cases += 1
    print(f"AppImage layout: {cases} synthetic file/native-verifier input cases "
          "(no application or filesystem executed).")


def self_test():
    image_layout_test()
    environment = {"GITHUB_ACTIONS": "true", PUBLIC: "true", "GITHUB_EVENT_NAME": "push",
                   "GITHUB_REF_TYPE": "tag", "GITHUB_REF_NAME": "v1.2.3",
                   "GITHUB_REF": "refs/tags/v1.2.3", "GITHUB_SERVER_URL": "https://github.com",
                   "GITHUB_REPOSITORY": "actual-owner/fork_name.repo"}
    base = "gh-releases-zsync|actual-owner|fork_name.repo|latest|"
    def no(call):
        try:
            call()
        except (ValueError, UnicodeError):
            return
        raise AssertionError("unexpected admission")
    for arch in ARCHES:
        expected = base + f"menrva-*-linux-{arch}.AppImage.zsync"
        assert locator("1.2.3", arch, environment) == expected
        fields = desktop_fields("1.2.3", arch, environment)
        assert fields == (f"X-AppImage-Name=Menrva\nX-AppImage-Version=1.2.3\nX-AppImage-Arch={arch}\n"
                          "X-AppImage-Homepage=https://github.com/actual-owner/fork_name.repo\n"
                          "X-AppImage-UpdateURL=https://github.com/actual-owner/fork_name.repo")
        for changes in ({PUBLIC: "false"}, {PUBLIC: ""}, {"GITHUB_ACTIONS": ""},
                        {"GITHUB_EVENT_NAME": "workflow_dispatch"},
                        {"GITHUB_REF_TYPE": "branch"}):
            changed = dict(environment, **changes)
            assert locator("1.2.3", arch, changed) == ""
            assert "UpdateURL" not in desktop_fields("1.2.3", arch, changed)
        for version in ("1.2.3-beta", "1.2.3-rc.1"):
            changed = dict(environment, GITHUB_REF_NAME="v"+version, GITHUB_REF="refs/tags/v"+version)
            assert locator(version, arch, changed) == expected  # existing latest policy
        for version in ("1.2.3-beta-nightly.20261225.1", "1.2.3-nightly.20261225.1"):
            changed = dict(environment, **{PUBLIC: "false"}, GITHUB_REF_NAME="v"+version, GITHUB_REF="refs/tags/v"+version)
            assert locator(version, arch, changed) == ""
            assert locator(version, arch, dict(changed, **{PUBLIC: "true"})) == ""  # fail closed even if gate wrong
    assert locator("1.2.3", "x86_64", {}) == ""
    no(lambda: locator("1.2.3", "armv7", environment))
    no(lambda: locator("../1.2.3", "x86_64", environment))
    for changes in ({"GITHUB_REF_NAME": "v1.2.4"}, {"GITHUB_REF": "refs/heads/main"},
                    {"GITHUB_SERVER_URL": "https://other.invalid"},
                    *({"GITHUB_REPOSITORY": repo} for repo in ("", "owner", "a/b/c", "a/b|latest",
                       "a/b\nX-AppImage-UpdateURL=bad", "../repo", "owner/..", "a--b/c",
                       "x"*40+"/repo", "owner/"+"a"*101))):
        no(lambda: locator("1.2.3", "x86_64", dict(environment, **changes)))

    name = artifact("1.2.3", "x86_64")
    fixture = bytes(range(256)) * 13
    sha = hashlib.sha1(fixture, usedforsecurity=False).hexdigest()
    # This is a header/extent fixture, NOT a valid zsync checksum table.
    header = (f"zsync: 0.6.2\nFilename: {name}\nMTime: Fri, 25 Dec 2026 00:00:00 +0000\n"
              f"Blocksize: 2048\nLength: {len(fixture)}\nHash-Lengths: 2,3,7\n"
              f"URL: {name}\nSHA-1: {sha}\n\n").encode()
    table = b"\x00" * 20
    def check(raw):
        verify_header(io.BytesIO(raw), len(raw), name, len(fixture), sha)
    check(header + table)
    for raw in (header + table[:-1], header + table + b"x",
                header.replace(b"Length: 3328", b"Length: 3329") + table,
                header.replace(sha.encode(), b"0"*40) + table,
                header.replace(b"URL: "+name.encode(), b"URL: https://other.invalid/p") + table,
                header.replace(b"Filename:", b"Junk:") + table,
                header.replace(b"Blocksize: 2048", b"Blocksize: 2047") + table,
                header.replace(b"\n\n", b"\nURL: another.AppImage\n\n") + table,
                header.replace(b"\n\n", b"\n") + table):
        no(lambda: check(raw))
    print("AppImage latest-channel/public gate, exact metadata, zsync header/extent and refusal fixtures passed (not a native build)")


def zsync_tool_test():
    require(shutil.which("zsyncmake") is not None, "zsyncmake missing")
    with tempfile.TemporaryDirectory(prefix="menrva-zsync-") as temp:
        dist = Path(temp)
        version, arch = "1.2.3", "x86_64"
        fresh(dist, version, arch)
        image = dist / artifact(version, arch)
        image.write_bytes(bytes(range(256)) * 13)
        sidecar = image.with_name(image.name + ".zsync")
        # The exact invocation used by appimagetool. A small ordinary file
        # verifies the real tool's control output, not the AppImage runtime.
        subprocess.run(["zsyncmake", "-u", image.name, image.name], cwd=dist, check=True,
                       timeout=30, stdout=subprocess.DEVNULL)
        verify_companion(sidecar, image, regular(image))
        def refused(call):
            try:
                call()
            except (ValueError, FileNotFoundError):
                return
            raise AssertionError("stale or corrupt artifact was admitted")
        refused(lambda: fresh(dist, version, arch))
        image.unlink()
        refused(lambda: fresh(dist, version, arch))  # stale companion alone
        image.symlink_to(dist / "not-present")
        sidecar.unlink()
        refused(lambda: fresh(dist, version, arch))  # dangling output symlink
        image.unlink()
        image.write_bytes(b"changed" * 100)
        subprocess.run(["zsyncmake", "-u", image.name, image.name], cwd=dist, check=True,
                       timeout=30, stdout=subprocess.DEVNULL)
        image.write_bytes(b"changed" * 99 + b"changex")  # same length, wrong digest
        refused(lambda: verify_companion(sidecar, image, regular(image)))
    print("Actual local zsyncmake generation/verification, stale output and same-size corruption controls passed (not a native AppImage build)")


def main(arguments):
    if arguments == ["--self-test"]:
        self_test()
    elif arguments == ["--zsync-self-test"]:
        zsync_tool_test()
    elif len(arguments) == 3 and arguments[0] in ("locator", "desktop"):
        command, version, arch = arguments
        if command == "locator":
            print(locator(version, arch, os.environ))
        else:
            print(desktop_fields(version, arch, os.environ))
    elif len(arguments) == 4 and arguments[0] in ("fresh", "verify"):
        command, version, arch, path = arguments
        if command == "fresh":
            fresh(Path(path), version, arch)
        else:
            verify(Path(path), version, arch, os.environ)
    else:
        raise ValueError("usage: appimage-update.py --self-test|--zsync-self-test|{locator,desktop} VERSION ARCH|{fresh,verify} VERSION ARCH DIST")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"AppImage verification failed: {error}", file=sys.stderr)
        sys.exit(1)
