#!/usr/bin/env python3
import importlib.util, io, json, tarfile, tempfile
from pathlib import Path
p=Path(__file__).with_name("prepare.py")
spec=importlib.util.spec_from_file_location("prepare",p);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
with tempfile.TemporaryDirectory() as td:
    t=Path(td)
    for arch,elf in (("x86_64",62),("aarch64",183)):
        root=f"menrva-1.2.3-linux-{arch}";a=t/(root+".tar.gz");sums=t/"SHA256SUMS.txt"
        names=list(m.mapping())+["lib/procraft/libprocraft_web_view.so","share/doc/procraft/papirus/README.md"]
        with tarfile.open(a,"w:gz") as tar:
            for name in names:
                if name=="share/applications/procraft.desktop":
                    data=b"[Desktop Entry]\nType=Application\nName=Menrva\nExec=menrva %F\nIcon=menrva\n"
                else:
                    data=bytearray(64)
                    if name.startswith(("bin/","lib/")):data[:6]=b"\x7fELF\x02\x01";data[18:20]=elf.to_bytes(2,"little")
                i=tarfile.TarInfo(root+"/"+name);i.size=len(data);tar.addfile(i,io.BytesIO(data))
        sums.write_text(m.digest(a)+"  "+a.name+"\n")
        out=t/arch;m.prepare("1.2.3",arch,a,sums,out)
        r=json.loads((out/"snap/snapcraft.yaml").read_text())
        assert r["name"]=="menrva" and r["confinement"]=="strict" and r["grade"]=="devel"
        assert set(r["apps"]["menrva"]["plugs"])==set(m.PLUGS) and "removable-media" not in m.PLUGS
        assert (out/"payload/bin/menrva").stat().st_mode & 0o111
        assert "${SNAP}/usr/share/icons/hicolor/256x256/apps/menrva.png" in (out/"payload/usr/share/applications/menrva.desktop").read_text()
        assert not (out/"payload/lib/procraft/libprocraft_web_view.so").exists()
        assert "$SNAP_USER_COMMON" in r["apps"]["menrva"]["environment"]["XDG_DATA_HOME"]
        try:m.prepare("1.2.3",arch,a,sums,out)
        except ValueError:pass
        else:raise AssertionError("existing output replaced")
        sums.write_text("f"*64+"  "+a.name+"\n")
        invalid=t/(arch+"-invalid")
        try:m.prepare("1.2.3",arch,a,sums,invalid)
        except ValueError:pass
        else:raise AssertionError("bad checksum admitted")
        assert not invalid.exists()
print("Snap strict baseline: both architecture recipe, exact staged source and refusal tests passed.")
