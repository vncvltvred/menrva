#!/usr/bin/env python3
"""Fail-closed ELF LOAD and ZIP page alignment for the actual Android APKs.

NDK llvm-readelf must succeed and enumerate every PT_LOAD in the packaged
ELF's program header table. Verify those binary headers too: an empty or
truncated tool listing must never be interpreted as zero failures.

Only arm64-v8a and x86_64 claim 16 KiB support. The separate legacy
armeabi-v7a release has a 4 KiB gate, not a 16 KiB compatibility claim.
This is a packaging check, not proof of runtime behavior on a 16 KiB device.
"""
import argparse
import hashlib
import io
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import zipfile

# ELF class, e_machine, minimum alignment in bytes.
ABIS = {"arm64-v8a": (2, 183, 16384), "x86_64": (2, 62, 16384), "armeabi-v7a": (1, 40, 4096)}
NATIVE = re.compile(r"lib/(arm64-v8a|x86_64|armeabi-v7a)/([A-Za-z0-9_.+-]+\.so)\Z")
HEX = re.compile(r"0x[0-9a-fA-F]+\Z")
MAX_LIB_BYTES = 512 << 20
MAX_APK_NATIVE_BYTES = 2 << 30
MAX_PHDRS = 4096
MAX_TOOL_OUTPUT = 8 << 20


def elf_loads(file, size, abi):
    """Read a bounded standard Android ET_DYN ELF32/64 program header table."""
    expected_class, expected_machine, min_align = ABIS[abi]
    if not 0 < size <= MAX_LIB_BYTES:
        raise ValueError("invalid ELF size")
    header = file.read(64)
    if len(header) < 16 or header[:4] != b"\x7fELF" or tuple(header[4:7]) != (expected_class, 1, 1):
        raise ValueError(f"expected {abi} little-endian ELF class {expected_class}")
    hfmt = "<HHIQQQIHHHHHH" if expected_class == 2 else "<HHIIIIIHHHHHH"
    pfmt = "<IIQQQQQQ" if expected_class == 2 else "<IIIIIIII"
    header_size = 16 + struct.calcsize(hfmt)
    ph_size = struct.calcsize(pfmt)
    if len(header) < header_size:
        raise ValueError("truncated ELF header")
    (kind, machine, version, _, phoff, _, _, ehsize, phentsize, phnum, _, _, _) = struct.unpack_from(hfmt, header, 16)
    if kind != 3 or machine != expected_machine or version != 1:
        raise ValueError(f"not an {abi} ET_DYN shared object (type={kind}, machine={machine})")
    # Android shared libraries have ordinary nonextended header tables.
    # Refuse unusual extended PN_XNUM rather than interpreting it as valid.
    if ehsize != header_size or phentsize != ph_size or not 0 < phnum <= MAX_PHDRS:
        raise ValueError("invalid or unsupported ELF program header table")
    if phoff < ehsize or phoff + phnum * phentsize > size:
        raise ValueError("ELF program header table lies outside the library")
    file.seek(phoff)
    result = []
    for _ in range(phnum):
        row = file.read(ph_size)
        if len(row) != ph_size:
            raise ValueError("truncated ELF program header")
        values = struct.unpack(pfmt, row)
        if expected_class == 2:
            kind, flags, offset, vaddr, paddr, filesz, memsz, align = values
        else:
            kind, offset, vaddr, paddr, filesz, memsz, flags, align = values
        if kind != 1:  # PT_LOAD only; RELRO/runtime behavior is out of scope.
            continue
        if align < min_align or align & (align - 1):
            raise ValueError(f"PT_LOAD alignment {align:#x} fails the {min_align}-byte power-of-two gate")
        if offset % align != vaddr % align:
            raise ValueError("PT_LOAD file offset and virtual address are incongruent")
        if filesz > memsz or offset > size or filesz > size - offset:
            raise ValueError("PT_LOAD extent lies outside the shared library")
        # RE/RW are the readelf flags; ignore unrelated OS-specific flag bits.
        result.append((offset, vaddr, paddr, filesz, memsz, flags & 7, align))
    if not result:
        raise ValueError("ELF contains no PT_LOAD segments")
    return result


def listed_loads(text):
    """Strict wide GNU/LLVM readelf LOAD rows, never a shell arithmetic parse."""
    if not text.strip() or len(text) > MAX_TOOL_OUTPUT:
        raise ValueError("empty or oversized readelf output")
    seen_table = False
    seen_header = False
    result = []
    for line in text.splitlines():
        if line.strip() == "Program Headers:":
            if seen_table:
                raise ValueError("multiple readelf program header tables")
            seen_table = True
            continue
        fields = line.split()
        if not fields:
            continue
        if seen_table and fields == ["Type", "Offset", "VirtAddr", "PhysAddr", "FileSiz", "MemSiz", "Flg", "Align"]:
            if seen_header:
                raise ValueError("multiple readelf program header columns")
            seen_header = True
            continue
        if not fields[0].startswith("LOAD"):
            continue
        # Wide format fields: type, five hex numbers, zero or more
        # flag columns containing R/W/E, then one hex alignment.
        if fields[0] != "LOAD" or not seen_header or len(fields) < 7:
            raise ValueError("malformed readelf LOAD row")
        nums = fields[1:6] + fields[-1:]
        flags = "".join(fields[6:-1])
        if not all(HEX.fullmatch(n) and len(n) <= 18 for n in nums) or not set(flags) <= set("RWE") or len(set(flags)) != len(flags):
            raise ValueError("malformed readelf LOAD numbers/flags")
        offset, vaddr, paddr, filesz, memsz, align = map(lambda s: int(s, 16), nums)
        flag_bits = sum(bit for flag, bit in (("R", 4), ("W", 2), ("E", 1)) if flag in flags)
        result.append((offset, vaddr, paddr, filesz, memsz, flag_bits, align))
    if not seen_header or not result:
        raise ValueError("readelf program header listing contains no LOAD rows")
    return result


def tool_output(args):
    # Do not use a pipe or command substitution which loses the producer's
    # exit status. Both resolved host tools are the pinned SDK/NDK executables.
    result = subprocess.run([str(a) for a in args], check=True, capture_output=True,
                            text=True, encoding="utf-8", errors="strict",
                            timeout=120, env=dict(os.environ, LC_ALL="C"))
    if result.stderr.strip():
        raise ValueError(f"{Path(args[0]).name} emitted diagnostics: {result.stderr[:512]}")
    if not result.stdout.strip() or len(result.stdout) > MAX_TOOL_OUTPUT:
        raise ValueError(f"{Path(args[0]).name} produced empty/oversized output")
    return result.stdout


def check_readelf(readelf, library, expected):
    actual = listed_loads(tool_output([readelf, "-lW", library]))
    if actual != expected:
        raise ValueError("readelf LOAD rows do not match the complete ELF program headers")


def check_zipalign(zipalign, apk, page_kib):
    output = tool_output([zipalign, "-c", "-P", str(page_kib), "-v", "4", apk])
    if output.splitlines()[-1].strip() != "Verification successful":
        raise ValueError("zipalign did not report successful verification")


def native_entries(archive, expected_abis):
    result = []
    seen = set()
    seen_abis = set()
    cores = set()
    total = 0
    for entry in archive.infolist():
        if entry.is_dir() or not entry.filename.startswith("lib/"):
            continue
        # No extraction using archive paths. Non-.so metadata stays outside
        # this ELF check, but every packaged native library must be accounted for.
        if not entry.filename.endswith(".so"):
            continue
        match = NATIVE.fullmatch(entry.filename)
        if not match:
            raise ValueError(f"unsupported native library path {entry.filename!r}")
        abi, name = match.groups()
        if abi not in expected_abis or entry.filename in seen:
            raise ValueError(f"unexpected ABI or duplicate native library: {entry.filename}")
        if not 0 < entry.file_size <= MAX_LIB_BYTES:
            raise ValueError(f"empty or oversized native library: {entry.filename}")
        # Symlinks/special files aren't actual shared libraries.
        mode = (entry.external_attr >> 16) & 0o170000
        if mode not in (0, 0o100000):
            raise ValueError(f"non-regular native ZIP entry: {entry.filename}")
        total += entry.file_size
        if total > MAX_APK_NATIVE_BYTES:
            raise ValueError("APK native library total exceeds verification budget")
        seen.add(entry.filename)
        seen_abis.add(abi)
        if name == "libmenrva_core.so":
            cores.add(abi)
        result.append((entry, abi))
    if not result or seen_abis != expected_abis or cores != expected_abis:
        raise ValueError(f"expected native core and libraries for {sorted(expected_abis)}, found {sorted(seen_abis)}")
    return result


def check_apk(apk, expected_abis, readelf, zipalign, verified):
    if not expected_abis or not expected_abis <= ABIS.keys():
        raise ValueError(f"unsupported or empty expected ABI set: {sorted(expected_abis)}")
    # No mixed legacy/64-bit release task is expected, but mixed packages
    # containing any 64-bit libraries still require the 16 KiB ZIP gate.
    zip_page = max(ABIS[abi][2] for abi in expected_abis) // 1024
    check_zipalign(zipalign, apk, zip_page)
    with zipfile.ZipFile(apk) as archive:
        entries = native_entries(archive, expected_abis)
        for entry, abi in entries:
            with tempfile.TemporaryDirectory(prefix="menrva-elf-align-") as tmp:
                library = Path(tmp) / "native.so"
                digest = hashlib.sha256()
                total = 0
                with archive.open(entry) as source, library.open("xb") as target:
                    while chunk := source.read(1 << 20):
                        total += len(chunk)
                        if total > entry.file_size or total > MAX_LIB_BYTES:
                            raise ValueError(f"{entry.filename}: exceeded native entry size")
                        digest.update(chunk)
                        target.write(chunk)
                if total != entry.file_size:
                    raise ValueError(f"{entry.filename}: native entry size mismatch")
                receipt = digest.hexdigest()
                key = (abi, receipt)
                if key not in verified:
                    try:
                        with library.open("rb") as handle:
                            expected = elf_loads(handle, total, abi)
                        check_readelf(readelf, library, expected)
                    except (ValueError, OSError, subprocess.SubprocessError) as error:
                        raise ValueError(f"{apk.name}/{entry.filename}: {error}") from error
                    verified[key] = (len(expected), min(row[-1] for row in expected))
                count, lowest = verified[key]
                print(f"    {apk.name} / {entry.filename} · {count} LOADs · minimum {lowest:#x} · SHA256 {receipt}")
    print(f"    {apk.name}: verified {len(entries)} native libraries and {zip_page} KiB ZIP alignment")
    return len(entries)


def fixture_elf(abi="x86_64", loads=2, align=0x4000, low_last=False):
    """Tiny hand-authored ELF headers. Never loaded/executed as a program."""
    klass, machine, _ = ABIS[abi]
    hf = "<HHIQQQIHHHHHH" if klass == 2 else "<HHIIIIIHHHHHH"
    pf = "<IIQQQQQQ" if klass == 2 else "<IIIIIIII"
    hs, ps = 16 + struct.calcsize(hf), struct.calcsize(pf)
    blob = bytearray(0x1000)
    blob[:7] = b"\x7fELF" + bytes([klass, 1, 1])
    struct.pack_into(hf, blob, 16, 3, machine, 1, 0, hs, 0, 0, hs, ps, loads, 0, 0, 0)
    rows = []
    for i in range(loads):
        flags, off, va, pa, fz, mz = 5 if i == 0 else 6, i * 0x100, i * 0x100, i * 0x100, 0x100, 0x100
        al = 0x1000 if low_last and i == loads - 1 else align
        values = (1, flags, off, va, pa, fz, mz, al) if klass == 2 else (1, off, va, pa, fz, mz, flags, al)
        struct.pack_into(pf, blob, hs + i * ps, *values)
        rows.append((off, va, pa, fz, mz, flags, al))
    return bytes(blob), rows


def fixture_listing(rows):
    lines = ["Elf file type is DYN (Shared object file)", "Program Headers:",
             "Type Offset VirtAddr PhysAddr FileSiz MemSiz Flg Align"]
    for off, va, pa, fz, mz, bits, al in rows:
        flags = " ".join(flag for flag, bit in (("R",4),("W",2),("E",1)) if bits & bit)
        lines.append(f"LOAD {off:#x} {va:#x} {pa:#x} {fz:#x} {mz:#x} {flags} {al:#x}")
    return "\n".join(lines)


def self_test():
    from unittest.mock import patch
    def refuse(action):
        try:
            action()
        except (ValueError, OSError, subprocess.SubprocessError):
            return
        raise AssertionError("fail-closed negative fixture was admitted")
    positive, rows = fixture_elf()
    expected = elf_loads(io.BytesIO(positive), len(positive), "x86_64")
    assert expected == rows
    legacy, legacy_rows = fixture_elf("armeabi-v7a", align=0x1000)
    assert elf_loads(io.BytesIO(legacy), len(legacy), "armeabi-v7a") == legacy_rows
    arm, arm_rows = fixture_elf("arm64-v8a", align=0x10000)
    assert elf_loads(io.BytesIO(arm), len(arm), "arm64-v8a") == arm_rows
    no_load=bytearray(positive)
    struct.pack_into("<I",no_load,64,4)
    struct.pack_into("<I",no_load,64+56,4)
    for data, abi in [(b"", "x86_64"), (positive, "arm64-v8a"), (bytes(no_load),"x86_64"),
                      (positive[:80], "x86_64"), (fixture_elf(loads=0)[0], "x86_64"),
                      (fixture_elf(low_last=True)[0], "x86_64"), (fixture_elf(align=0x6000)[0], "x86_64")]:
        refuse(lambda: elf_loads(io.BytesIO(data), len(data), abi))
    text = fixture_listing(rows)
    assert listed_loads(text) == expected
    for listing in ("", "readelf failed", fixture_listing([]), text.replace("LOAD 0x0", "LOAD missing"),
                    text.replace("0x4000", "0xG000", 1), text.replace("LOAD ", "LOADX ", 1)):
        refuse(lambda: listed_loads(listing))
    for listing in (fixture_listing(rows[:1]), text.replace("0x4000", "0x1000", 1)):
        with patch("subprocess.run", return_value=subprocess.CompletedProcess([],0,listing,"")):
            refuse(lambda: check_readelf("readelf", Path("library.so"), expected))
    for error in (subprocess.CalledProcessError(1, ["readelf"], output=text),
                  subprocess.TimeoutExpired(["readelf"], 120)):
        with patch("subprocess.run", side_effect=error):
            refuse(lambda: check_readelf("readelf", Path("library.so"), expected))
    with patch("subprocess.run", return_value=subprocess.CompletedProcess([],0,"","")):
        refuse(lambda: check_readelf("readelf", Path("library.so"), expected))
    with patch("subprocess.run", return_value=subprocess.CompletedProcess([],0,text,"truncated header")):
        refuse(lambda: check_readelf("readelf", Path("library.so"), expected))
    with patch("subprocess.run", return_value=subprocess.CompletedProcess([],0,text,"")) as ran:
        check_readelf("readelf", Path("library.so"), expected)
        assert ran.call_args.kwargs["check"] is True
    with patch("subprocess.run", return_value=subprocess.CompletedProcess([],0,"Verification successful\n","")):
        check_zipalign("zipalign", Path("app.apk"), 16)
    with patch("subprocess.run", return_value=subprocess.CompletedProcess([],0,"no verification receipt","")):
        refuse(lambda: check_zipalign("zipalign", Path("app.apk"), 16))
    def archive(items):
        blob = io.BytesIO()
        with zipfile.ZipFile(blob,"w") as z:
            for name,data in items:
                z.writestr(name,data)
        blob.seek(0)
        return zipfile.ZipFile(blob)
    core = ("lib/x86_64/libmenrva_core.so",positive)
    jna = ("lib/x86_64/libjnidispatch.so",positive)
    with archive([core,jna]) as z:
        assert len(native_entries(z,{"x86_64"}))==2
    for items in ([],[jna],[("lib/x86_64/libmenrva_core.so",b"")],
                  [core,("lib/armeabi-v7a/libjnidispatch.so",legacy)],
                  [core,("lib/x86_64/inner/libbad.so",positive)],
                  [core,("lib/x86_64/../../bad.so",positive)]):
        with archive(items) as z:
            refuse(lambda: native_entries(z,{"x86_64"}))
    print("ELF alignment binary/parser/failed-tool/empty/no-LOAD/legacy/ZIP inventory fixtures passed (synthetic)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--readelf")
    parser.add_argument("--zipalign")
    parser.add_argument("--apk", nargs=2, action="append", metavar=("ABIS", "APK"),
                        help="comma-separated expected ABIs and the signed APK path; repeat per artifact")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if not args.apk or not args.readelf or not args.zipalign:
        parser.error("--readelf, --zipalign and at least one --apk ABI_SET PATH are required")
    try:
        verified = {}
        count = 0
        paths = set()
        for abi_list, path_name in args.apk:
            path = Path(path_name)
            if path in paths:
                raise ValueError(f"duplicate APK argument: {path}")
            paths.add(path)
            split = abi_list.split(",")
            if len(set(split)) != len(split):
                raise ValueError(f"duplicate ABI argument: {abi_list}")
            count += check_apk(path, set(split), args.readelf, args.zipalign, verified)
        print(f"Verified {len(paths)} APKs, {count} native entries and {len(verified)} distinct ABI/ELF receipts.")
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error


if __name__ == "__main__":
    main()
