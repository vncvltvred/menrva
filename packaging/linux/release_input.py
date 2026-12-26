"""Shared native packaging admission for an exact portable release payload."""
import hashlib,re,tarfile
from pathlib import Path

EDGES=(16,24,32,48,64,128,256,512)
ARCH={"x86_64":62,"aarch64":183}

def digest(path):
    h=hashlib.sha256()
    with path.open("rb") as f:
        for b in iter(lambda:f.read(1024*1024),b""):h.update(b)
    return h.hexdigest()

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
