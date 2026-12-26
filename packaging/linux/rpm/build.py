#!/usr/bin/env python3
"""Build a native binary RPM pair from one verified Menrva release tarball."""
import argparse, hashlib, os, platform, re, shutil, subprocess, tarfile, tempfile
from pathlib import Path, PurePosixPath

EDGES=(16,24,32,48,64,128,256,512)
ARCH={"x86_64":62,"aarch64":183}

def digest(path):
    h=hashlib.sha256()
    with path.open("rb") as f:
        for b in iter(lambda:f.read(1024*1024),b""):h.update(b)
    return h.hexdigest()

def version_info(version):
    m=re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-[A-Za-z0-9-]+(?:\.[A-Za-z0-9]+)*)?",version)
    if not m or len(version)>128:raise ValueError("invalid release version")
    return version.replace("-","~",1).replace("-",".")

def checksum(sums,archive):
    matches=[]
    for line in sums.read_text().splitlines():
        m=re.fullmatch(r"([0-9a-f]{64}) [ *](.+)",line)
        if m and m[2]==archive.name:matches.append(m[1])
        elif line.endswith(" "+archive.name) or line.endswith("*"+archive.name):raise ValueError("malformed archive checksum")
    if len(matches)!=1 or digest(archive)!=matches[0]:raise ValueError("missing, ambiguous or mismatched checksum")
    return matches[0]

def inspect(archive,version,arch):
    expected_root=f"menrva-{version}-linux-{arch}"
    if arch not in ARCH or archive.name!=expected_root+".tar.gz":raise ValueError("archive identity mismatch")
    required={"bin/menrva","lib/procraft/libprocraft_web_view.so","share/applications/procraft.desktop","share/mime/packages/procraft.xml"}
    required.update(f"share/doc/procraft/{x}" for x in ("LICENSE-MIT","LICENSE-APACHE","NOTICE","ATTRIBUTION.md"))
    required.update(f"share/icons/hicolor/{x}x{x}/apps/menrva.png" for x in EDGES)
    required.add("share/doc/procraft/papirus/README.md")
    seen=set();found=set();total=0
    with tarfile.open(archive,"r|gz") as tf:
        for m in tf:
            name=m.name
            if name in seen or name.startswith("/") or any(x in ("",".","..") for x in name.split("/")) or name.split("/")[0]!=expected_root:
                raise ValueError("unsafe or duplicate archive member")
            seen.add(name)
            if not(m.isdir() or m.isreg()):raise ValueError("non-regular archive member")
            if m.isdir():continue
            rel=name[len(expected_root)+1:];found.add(rel);total+=m.size
            if total>1024**3 or len(seen)>4096:raise ValueError("archive budget exceeded")
            if rel in ("bin/menrva","lib/procraft/libprocraft_web_view.so"):
                f=tf.extractfile(m);head=f.read(64)
                if len(head)!=64 or head[:6]!=b"\x7fELF\x02\x01" or int.from_bytes(head[18:20],"little")!=ARCH[arch]:
                    raise ValueError("wrong ELF architecture")
    if not required.issubset(found):raise ValueError("required payload missing")
    return found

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
