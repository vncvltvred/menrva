#!/usr/bin/env python3
"""Exact unchanged source resource receipts and real isolated installed leaves."""
import hashlib
import importlib.util
from pathlib import Path
import runpy
import tarfile
import tempfile

here=Path(__file__).resolve().parent
repo=here.parents[1]
spec=importlib.util.spec_from_file_location("installed_assets",here/"installed-assets.py")
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
fixture=runpy.run_path(str(here/"release-input-appstream-test.py"))
make=fixture["archive"]
metadata=[(name,mdata) for name,mdata in (
    (f"share/metainfo/{m.ID}.metainfo.xml",fixture["appstream"].render(True)),
    (f"share/doc/procraft/{m.ID}.metainfo.xml",fixture["appstream"].render(False)),
)]
with tempfile.TemporaryDirectory() as td:
    base=Path(td);cases=0
    for arch in ("x86_64","aarch64"):
        for kind in ("rpm","flatpak"):
            path,sums=make(base/f"{arch}-{kind}","1.2.3",arch,metadata)
            entries=m.expected("1.2.3",arch,path,sums,repo,kind)
            assert len(entries)==14
            root=base/f"installed-{arch}-{kind}";root.mkdir()
            forward=m.mapping(kind)
            forward[f"share/doc/procraft/{m.ID}.metainfo.xml"]=f"{'/usr' if kind=='rpm' else '/app'}/share/metainfo/{m.ID}.metainfo.xml"
            prefix=f"menrva-1.2.3-linux-{arch}/"
            with tarfile.open(path,"r:gz") as archive:
                for name,dest in forward.items():
                    data=archive.extractfile(prefix+name).read()
                    assert hashlib.sha256(data).hexdigest()==entries[dest]
                    leaf=root/dest.lstrip("/");leaf.parent.mkdir(parents=True,exist_ok=True);leaf.write_bytes(data)
            m.verify(root,entries)
            cases+=1
            for name in entries:
                leaf=root/name.lstrip("/");old=leaf.read_bytes()
                for fault in ("changed","empty","missing","linked"):
                    target=base/"foreign";target.write_bytes(old)
                    if fault=="changed":leaf.write_bytes(bytes([old[0]^1])+old[1:])
                    elif fault=="empty":leaf.write_bytes(b"")
                    elif fault=="missing":leaf.unlink()
                    else:leaf.unlink();leaf.symlink_to(target)
                    try:m.verify(root,entries)
                    except (OSError,ValueError):pass
                    else:raise AssertionError((arch,kind,name,fault))
                    assert target.read_bytes()==old
                    if leaf.is_symlink():leaf.unlink()
                    leaf.write_bytes(old);cases+=1
            m.verify(root,entries)
    old=base/"old-tag/packaging/linux";old.mkdir(parents=True)
    (old/"package.sh").write_text("# no historical AppStream component\n")
    path,sums=make(base/"old-archive","1.2.1","x86_64",[])
    assert len(m.expected("1.2.1","x86_64",path,sums,base/"old-tag","rpm"))==13
    cases+=1
print(f"Exact native shared-resource source/destination receipts: {cases} actual isolated controls.")
