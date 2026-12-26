#!/usr/bin/env python3
"""Offline input admission; cannot certify a native RPM transaction."""
import importlib.util, io, tarfile, tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("build",Path(__file__).with_name("build.py"))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)

with tempfile.TemporaryDirectory() as temp:
    t=Path(temp);root="menrva-1.2.3-beta.2-linux-x86_64";archive=t/(root+".tar.gz");sums=t/"SHA256SUMS.txt"
    names=["bin/menrva","lib/procraft/libprocraft_web_view.so","share/applications/procraft.desktop","share/mime/packages/procraft.xml","share/doc/procraft/papirus/README.md"]
    names += ["share/doc/procraft/"+x for x in ("LICENSE-MIT","LICENSE-APACHE","NOTICE","ATTRIBUTION.md")]
    names += [f"share/icons/hicolor/{n}x{n}/apps/menrva.png" for n in m.EDGES]
    def create(extra=None, wrong=False, missing=False, link=False):
        with tarfile.open(archive,"w:gz") as a:
            for n in names:
                if missing and n=="bin/menrva":continue
                data=bytearray(64)
                if n.startswith(("bin/","lib/")):
                    data[:6]=b"\x7fELF\x02\x01";data[18:20]=(183 if wrong else 62).to_bytes(2,"little")
                info=tarfile.TarInfo(root+"/"+n);info.size=len(data);a.addfile(info,io.BytesIO(data))
            if extra:
                info=tarfile.TarInfo(extra)
                if link:info.type=tarfile.SYMTYPE;info.linkname="/etc/passwd"
                a.addfile(info)
    version="1.2.3-beta.2"
    assert m.version_info(version)=="1.2.3~beta.2"
    for invalid in ("../1.2.3","1.2.3%{name}","1.2.3+metadata"):
        try:m.version_info(invalid)
        except ValueError:pass
        else:raise AssertionError(invalid)
    create()
    sums.write_text(m.digest(archive)+"  "+archive.name+"\n")
    assert m.checksum(sums,archive)==m.digest(archive)
    assert m.inspect(archive,version,"x86_64")==set(names)
    original=sums.read_text();sums.write_text(original+original)
    try:m.checksum(sums,archive)
    except ValueError:pass
    else:raise AssertionError("duplicate accepted")
    for args in ({"wrong":True},{"missing":True},{"extra":root+"/../evil"},{"extra":root+"/bin/menrva"},{"extra":root+"/foreign","link":True}):
        create(**args)
        try:m.inspect(archive,version,"x86_64")
        except ValueError:pass
        else:raise AssertionError(args)
    print("RPM input admission: archive digest, version, architecture, duplicate, traversal, required paths and symlinks checked.")
