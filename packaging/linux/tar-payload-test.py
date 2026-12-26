#!/usr/bin/env python3
import importlib.util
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
           "share/彩墨 🎨.txt")
    for name in files:
        f=root/name; f.parent.mkdir(parents=True,exist_ok=True); f.write_bytes(name.encode())
        f.chmod(0o700 if name.startswith("bin/") else 0o600)
    output=base/(root.name+".tar.gz")
    m.create(root,output,1000); first=output.read_bytes()
    for f in root.rglob("*"):
        os.utime(f,(9999,9999))
        f.chmod(0o777 if f.is_dir() or f.parent.name=="bin" else 0o666)
    m.create(root,output,1000); assert output.read_bytes()==first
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
