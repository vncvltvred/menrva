#!/usr/bin/env python3
import importlib.util
import gzip
import io
import subprocess
import tarfile
import os
from pathlib import Path
import tempfile

p=Path(__file__).resolve().with_name("tar-payload.py")
spec=importlib.util.spec_from_file_location("payload",p)
m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m)

with tempfile.TemporaryDirectory() as t:
    base=Path(t); root=base/"menrva-1.2.3-linux-x86_64"; root.mkdir()
    files=("bin/menrva","bin/procraft","lib/procraft/libprocraft_web_view.so",
           "share/applications/procraft.desktop","share/mime/packages/procraft.xml",
           "share/doc/procraft/LICENSE-MIT","share/doc/procraft/LICENSE-APACHE",
           "share/doc/procraft/NOTICE","share/doc/procraft/ATTRIBUTION.md",
           "share/彩墨 🎨.txt", "share/doc/procraft/papirus/README.md")
    files += tuple(f"share/icons/hicolor/{edge}x{edge}/apps/{name}.png"
                   for edge in (16,24,32,48,64,128,256,512) for name in ("menrva","procraft"))
    for name in files:
        f=root/name; f.parent.mkdir(parents=True,exist_ok=True); f.write_bytes((name.rsplit("/",1)[0] if name.endswith(".png") else name).encode())
        f.chmod(0o700 if name.startswith("bin/") else 0o600)
    output=base/(root.name+".tar.gz")
    m.create(root,output,1000); first=output.read_bytes()
    for f in root.rglob("*"):
        os.utime(f,(9999,9999))
        f.chmod(0o777 if f.is_dir() or f.parent.name=="bin" else 0o666)
    m.create(root,output,1000); assert output.read_bytes()==first
    from unittest.mock import patch
    for env in ({"TAR_OPTIONS": "--blocking-factor=4"},
                {"TAR_OPTIONS": "--blocking-factor=64"},
                {"TAR_OPTIONS": "--exclude=*.png"},
                {"GZIP": "--rsyncable"},
                {"TAR_OPTIONS": "--blocking-factor=64", "GZIP": "--rsyncable"},
                {"TAR_OPTIONS": "--not-a-valid-tar-option", "GZIP": "--not-a-valid-gzip-option"}):
        with patch.dict(os.environ, env):
            m.create(root, output, 1000)
            assert output.read_bytes()==first, env
    print("Six inherited producer-option variants preserve exact portable archive bytes.")
    # Matching tar members are insufficient if the compressed frame or final
    # tar records are damaged. Exercise both verify and the actual publication
    # path with a mocked gzip producer returning the exact malformed bytes.
    raw = gzip.decompress(first)
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as archive:
        list(archive)
        end = archive.offset
    assert raw[end:end+1024] == b"\0"*1024
    bad_crc = first[:-8] + bytes([first[-8] ^ 1]) + first[-7:]
    mutations = {
        "missing-trailer": first[:-8],
        "missing-final-byte": first[:-1],
        "wrong-crc": bad_crc,
        "trailing-garbage": first+b"not-a-gzip-member",
        "missing-tar-end": gzip.compress(raw[:end], mtime=0),
        "one-tar-end-block": gzip.compress(raw[:end+512], mtime=0),
        "nonzero-first-end": gzip.compress(raw[:end]+b"X"+raw[end+1:], mtime=0),
        "nonzero-tail": gzip.compress(raw[:end+1024]+b"X"+raw[end+1025:], mtime=0),
        # The first end block has already been consumed by the parser.
        "excessive-zero-tail": gzip.compress(raw[:end+512]+b"\0"*(1024**2+512), mtime=0),
    }
    expected = m.inventory(root)
    m.verify(output, expected, 1000)
    for label, content in {
        "minimum-tail": gzip.compress(raw[:end+1024], mtime=0),
        "maximum-tail": gzip.compress(raw[:end+512]+b"\0"*(1024**2), mtime=0),
        "split-member-tail": gzip.compress(raw[:end+512], mtime=0)+gzip.compress(b"\0"*512, mtime=0),
    }.items():
        artifact = base / (label + ".gz")
        artifact.write_bytes(content)
        m.verify(artifact, expected, 1000)
    for label, content in mutations.items():
        artifact = base / (label + ".gz")
        artifact.write_bytes(content)
        try:
            m.verify(artifact, expected, 1000)
        except (ValueError, OSError, EOFError, tarfile.TarError):
            pass
        else:
            raise AssertionError("accepted invalid archive " + label)
        original_run = m.subprocess.run
        def producer(cmd, *, stdin, stdout, env):
            assert cmd == ["gzip","-n","-6"]
            assert "TAR_OPTIONS" not in env and "GZIP" not in env
            stdin.read()  # drain the real producer so its successful exit is independent
            stdout.write(content)
            return subprocess.CompletedProcess(cmd, 0)
        try:
            m.subprocess.run = producer
            try:
                m.create(root, output, 1000)
            except (ValueError, OSError, EOFError, tarfile.TarError):
                pass
            else:
                raise AssertionError("published invalid archive " + label)
        finally:
            m.subprocess.run = original_run
        assert output.read_bytes()==first and not list(base.glob(".portable-*")), label
    print("Nine malformed compressed/tar framing cases refused in verify and publication; three valid boundary/split-member controls passed.")
    for path, replacement in (
        ("share/icons/hicolor/32x32/apps/menrva.png", None),
        ("share/icons/hicolor/256x256/apps/procraft.png", None),
        ("share/icons/hicolor/16x16/apps/procraft.png", b"mismatch"),
        ("share/icons/hicolor/64x64/apps/menrva.png", b""),
        ("share/doc/procraft/papirus/README.md", None),
    ):
        item=root/path; old=item.read_bytes()
        if replacement is None: item.unlink()
        else: item.write_bytes(replacement)
        try:m.create(root, output, 1000)
        except ValueError:pass
        else:raise AssertionError("incomplete icon/document publication " + path)
        assert output.read_bytes()==first
        item.write_bytes(old);item.chmod(0o666)
    print("Five exact required icon/document refusals preserve prior archive.")
    bad=root/"foreign"
    bad.symlink_to("/etc/passwd")
    try:m.create(root,output,1000)
    except ValueError:pass
    else:raise AssertionError("symlink accepted")
    assert output.read_bytes()==first
    bad.unlink(); (root/"bin/procraft").unlink()
    try:m.create(root,output,1000)
    except ValueError:pass
    else:raise AssertionError("missing launcher accepted")
    assert output.read_bytes()==first
    assert not list(base.glob(".portable-*"))
    print("Reproducible TAR bytes; unsafe and incomplete staging refused without replacing earlier archive.")
