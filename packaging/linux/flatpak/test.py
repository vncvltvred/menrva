#!/usr/bin/env python3
import importlib.util
from pathlib import Path
p=Path(__file__).with_name("prepare.py")
spec=importlib.util.spec_from_file_location("prepare",p);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
r=m.recipe(Path("menrva-1.2.3-linux-x86_64.tar.gz"),"a"*64)
assert r["id"] == m.ID and r["command"] == "menrva"
assert r["runtime-version"] == "25.08"
assert r["modules"][0]["sources"][0]["sha256"] == "a"*64
assert "--device=dri" in r["finish-args"]
assert all(not a.startswith(("--filesystem=", "--socket=session-bus", "--socket=system-bus")) for a in r["finish-args"])
commands=r["modules"][0]["build-commands"]
assert sum(m.ID+".desktop" in x and x.startswith("install ") for x in commands) == 1
assert sum(m.ID+".png" in x for x in commands)==len(m.EDGES)
assert not any("libprocraft_web_view.so" in x for x in commands)
assert all(m.VERSION.fullmatch(v) for v in ("1.2.3","1.2.3-beta","1.2.3-rc.2"))
assert all(not m.VERSION.fullmatch(v) for v in ("v1.2.3","1.2.3;cmd","1.2.3-nightly.1","1.2.3\n"))
print("Flatpak exact manifest identity, bounded permission and ABI policy passed.")

# Drive actual prepare against admitted archive bytes, not only recipe generation.
import io, tarfile, tempfile, json
with tempfile.TemporaryDirectory() as td:
    t=Path(td)
    for arch, elf in (("x86_64",62),("aarch64",183)):
        root=f"menrva-1.2.3-linux-{arch}"
        archive=t/(root+".tar.gz")
        sums=t/"SHA256SUMS.txt"
        names=["bin/menrva","lib/procraft/libprocraft_web_view.so","share/applications/procraft.desktop","share/mime/packages/procraft.xml","share/doc/procraft/papirus/README.md"]
        names += [f"share/doc/procraft/{x}" for x in ("LICENSE-MIT","LICENSE-APACHE","NOTICE","ATTRIBUTION.md")]
        names += [f"share/icons/hicolor/{x}x{x}/apps/menrva.png" for x in m.EDGES]
        with tarfile.open(archive,"w:gz") as tar:
            for name in names:
                b=bytearray(64)
                if name.startswith(("bin/","lib/")):
                    b[:6]=b"\x7fELF\x02\x01";b[18:20]=elf.to_bytes(2,"little")
                info=tarfile.TarInfo(root+"/"+name);info.size=len(b);tar.addfile(info,io.BytesIO(b))
        sums.write_text(m.digest(archive)+"  "+archive.name+"\n")
        out=t/arch
        m.prepare("1.2.3",arch,archive,sums,out)
        assert (out/archive.name).read_bytes()==archive.read_bytes()
        assert json.loads((out/(m.ID+".json")).read_text())["modules"][0]["sources"][0]["sha256"] == m.digest(archive)
        assert (out/(m.ID+".metainfo.xml")).read_bytes()==m.render(False)
        try:m.prepare("1.2.3",arch,archive,sums,out)
        except ValueError:pass
        else:raise AssertionError("existing recipe replaced")
        sums.write_text("f"*64+"  "+archive.name+"\n")
        invalid=t/(arch+"-invalid")
        try:m.prepare("1.2.3",arch,archive,sums,invalid)
        except ValueError:pass
        else:raise AssertionError("bad checksum admitted")
        assert not invalid.exists()
print("Both architecture admissions, copied archive, metadata bytes and refusals passed.")
