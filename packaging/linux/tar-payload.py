#!/usr/bin/env python3
"""Publish deterministic, verified Menrva portable tarballs from one staged tree."""
import gzip
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import tempfile

def hash_stream(stream):
    # Python 3.10 on the Ubuntu 22.04 release builder.
    digest=hashlib.sha256()
    for data in iter(lambda:stream.read(1024*1024),b""):
        digest.update(data)
    return digest.hexdigest()

def hash_file(path):
    with path.open("rb") as f:
        return hash_stream(f)

def inventory(root: Path):
    entries = {}
    for path in [root, *sorted(root.rglob("*"))]:
        rel = path.relative_to(root.parent).as_posix()
        info = path.lstat()
        if stat.S_ISDIR(info.st_mode):
            entries[rel] = ("d", 0, None, 0o755)
        elif stat.S_ISREG(info.st_mode):
            entries[rel] = ("f", info.st_size, hash_file(path), 0o755 if info.st_mode & 0o111 else 0o644)
        else:
            raise ValueError(f"unsupported payload entry: {rel}")
    return entries

class TarReader:
    """Track the last logical tar block while gzip verifies its own framing."""
    def __init__(self, source):
        self.source = source
        self.last_zero_block = False

    def read(self, size=-1):
        data = self.source.read(size)
        self.last_zero_block = len(data) == tarfile.BLOCKSIZE and not any(data)
        return data

    def tell(self):
        return self.source.tell()

    def seek(self, *args):
        self.last_zero_block = False
        return self.source.seek(*args)


def verify(archive, expected, epoch):
    seen = set()
    # tarfile's r|gz stream can stop at the tar end marker without validating
    # the gzip trailer. Use GzipFile explicitly and drain through its EOF, which
    # validates the CRC and uncompressed length of every compressed member.
    # https://docs.python.org/3/library/gzip.html
    with gzip.open(archive, "rb") as source:
        reader = TarReader(source)
        with tarfile.open(fileobj=reader, mode="r:") as tar:
            for member in tar:
                name = member.name
                if name in seen or name not in expected:
                    raise ValueError(f"unexpected/duplicate archive member: {name}")
                seen.add(name)
                kind, size, digest, mode = expected[name]
                if (member.uid, member.gid, member.mtime, member.mode & 0o7777) != (0,0,epoch,mode):
                    raise ValueError(f"non-normalized archive metadata: {name}")
                if kind == "d":
                    if not member.isdir(): raise ValueError(f"not a directory: {name}")
                else:
                    if not member.isfile() or member.size != size:
                        raise ValueError(f"invalid regular file: {name}")
                    f = tar.extractfile(member)
                    if f is None or hash_stream(f) != digest:
                        raise ValueError(f"payload differs: {name}")
            if seen != expected.keys():
                raise ValueError("incomplete payload archive")
            # The parser has consumed the first logical all-zero end block,
            # not merely encountered an unreadable or invalid next header.
            if not reader.last_zero_block or reader.tell() != tar.offset + tarfile.BLOCKSIZE:
                raise ValueError("missing portable tar end block")
        padding = 0
        for chunk in iter(lambda: source.read(64 * 1024), b""):
            padding += len(chunk)
            # Match release_input.py's consumer limit after the first marker.
            if padding > 1024**2 or chunk.strip(b"\0"):
                raise ValueError("invalid portable tar end padding")
        if padding < tarfile.BLOCKSIZE or padding % tarfile.BLOCKSIZE:
            raise ValueError("incomplete portable tar end padding")

def create(root: Path, output: Path, epoch: int):
    if root.is_symlink() or not root.is_dir():
        raise ValueError("payload root must be a directory")
    if not re.fullmatch(r"menrva-[0-9A-Za-z][0-9A-Za-z.-]{0,127}-linux-(x86_64|aarch64)",root.name):
        raise ValueError("invalid portable archive root")
    if not 0 <= epoch <= 0x7fff_ffff_ffff_ffff:
        raise ValueError("invalid SOURCE_DATE_EPOCH")
    if output.name != root.name+".tar.gz" or output.is_symlink() or (output.exists() and not output.is_file()):
        raise ValueError("invalid portable artifact destination")
    expected=inventory(root)
    # Existing release API names these entries; future new files are included in the exact inventory.
    required=("bin/menrva", "bin/procraft", "lib/procraft/libprocraft_web_view.so",
              "share/applications/procraft.desktop","share/mime/packages/procraft.xml",
              "share/doc/procraft/LICENSE-MIT","share/doc/procraft/LICENSE-APACHE",
              "share/doc/procraft/NOTICE","share/doc/procraft/ATTRIBUTION.md",
              "share/doc/procraft/papirus/README.md")
    edges = (16, 24, 32, 48, 64, 128, 256, 512)
    required += tuple(f"share/icons/hicolor/{edge}x{edge}/apps/{name}.png"
                      for edge in edges for name in ("menrva", "procraft"))
    if any(expected.get(root.name+"/"+x,("",0,None,0))[0] != "f"
           or expected.get(root.name+"/"+x,("",0,None,0))[1] == 0 for x in required):
        raise ValueError("required portable payload file missing or empty")
    for edge in edges:
        icon = root.name + f"/share/icons/hicolor/{edge}x{edge}/apps/"
        if expected[icon+"menrva.png"] != expected[icon+"procraft.png"]:
            raise ValueError("portable compatibility icon differs")
    with tempfile.NamedTemporaryFile(prefix=".portable-",suffix=".tar.gz",dir=output.parent,delete=False) as temp:
        temporary=Path(temp.name)
        try:
            # Normalize modes using a symbolic tar mode so executables remain executable.
            cmd=["tar","--format=gnu","--blocking-factor=20","--sort=name",f"--mtime=@{epoch}","--owner=0","--group=0","--numeric-owner",
                 "--mode=u=rwX,go=rX","-C",str(root.parent),"-cf","-",root.name]
            # Inherited producer options must not alter qualified output
            # framing, compression, content or reproducibility.
            env = dict(os.environ)
            env.pop("TAR_OPTIONS", None)
            env.pop("GZIP", None)
            tar=subprocess.Popen(cmd, stdout=subprocess.PIPE, env=env)
            try:
                gz=subprocess.run(["gzip","-n","-6"],stdin=tar.stdout,stdout=temp,env=env)
            finally:
                tar.stdout.close()
                status=tar.wait()
            if gz.returncode or status:
                raise RuntimeError("portable archive generation failed")
            temp.flush()
            os.fsync(temp.fileno())
            verify(temporary,expected,epoch)
            # The sources are owned staging entries, nevertheless verify they
            # remained identical before publishing the archive.
            if inventory(root) != expected:
                raise ValueError("payload changed during archiving")
            temporary.chmod(0o644)
            os.replace(temporary, output)
        finally:
            temporary.unlink(missing_ok=True)

if __name__ == "__main__":
    create(Path(sys.argv[1]),Path(sys.argv[2]),int(sys.argv[3]))
