#!/usr/bin/env python3
"""Build a native binary RPM pair from one verified Menrva release tarball."""
import argparse, hashlib, os, platform, re, shutil, subprocess, tarfile, tempfile
from pathlib import Path, PurePosixPath

import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from release_input import ARCH, EDGES, checksum, digest, inspect

def version_info(version):
    m=re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-[A-Za-z0-9-]+(?:\.[A-Za-z0-9]+)*)?",version)
    if not m or len(version)>128:raise ValueError("invalid release version")
    return version.replace("-","~",1).replace("-",".")

def main():
    p=argparse.ArgumentParser();p.add_argument("--version",required=True);p.add_argument("--arch",choices=ARCH,required=True);p.add_argument("--archive",type=Path,required=True);p.add_argument("--checksums",type=Path,required=True);p.add_argument("--out",type=Path);p.add_argument("--check",action="store_true")
    a=p.parse_args();v=version_info(a.version);receipt=checksum(a.checksums,a.archive);inspect(a.archive,a.version,a.arch)
    if a.check:print("Verified exact RPM input",receipt,v);return
    if platform.machine()!=a.arch or not a.out:raise ValueError("native host and output directory required")
    a.out.mkdir(parents=True,exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="menrva-rpm-") as temp:
        top=Path(temp)
        for sub in ("BUILD","BUILDROOT","RPMS","SOURCES","SPECS","SRPMS"):(top/sub).mkdir()
        source=top/"SOURCES"/a.archive.name;shutil.copyfile(a.archive,source)
        if digest(source)!=receipt:raise ValueError("archive changed while staging")
        spec=Path(__file__).with_name("menrva.spec")
        cmd=["rpmbuild","-bb","--target",a.arch,"--define",f"_topdir {top}","--define",f"artifact_version {a.version}","--define",f"artifact_arch {a.arch}","--define",f"package_version {v}",str(spec)]
        subprocess.run(cmd,check=True)
        paths=sorted((top/"RPMS").rglob("*.rpm"));names=set()
        for f in paths:
            name,ver,arch=subprocess.check_output(["rpm","-qp","--qf","%{NAME} %{VERSION} %{ARCH}",str(f)],text=True).split()
            if name in names or name not in ("menrva","menrva-webview") or ver!=v or arch!=a.arch:raise ValueError("unexpected RPM output")
            names.add(name)
        if names!={"menrva","menrva-webview"} or len(paths)!=2:raise ValueError("incomplete RPM pair")
        if any((a.out/f.name).exists() for f in paths):raise ValueError("refusing existing RPM output")
        for f in paths:
            target=a.out/f.name
            with tempfile.NamedTemporaryFile(dir=a.out,prefix=".rpm-",delete=False) as tmp:
                staged=Path(tmp.name)
                try:
                    with f.open("rb") as src:shutil.copyfileobj(src,tmp)
                    tmp.flush();os.fsync(tmp.fileno());staged.chmod(0o644)
                    if digest(staged)!=digest(f):raise ValueError("RPM staging differs")
                    os.link(staged,target)
                finally:staged.unlink(missing_ok=True)
            print(target,digest(target))

if __name__=="__main__":main()
