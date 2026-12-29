"""Shared native packaging admission for an exact portable release payload."""
import argparse
import gzip,hashlib,importlib.util,re,tarfile
from pathlib import Path

EDGES=(16,24,32,48,64,128,256,512)
ARCH={"x86_64":62,"aarch64":183}
ID = "hex.vncvltvred.menrva"
APPSTREAM = {
    "share/metainfo/" + ID + ".metainfo.xml": True,
    "share/doc/procraft/" + ID + ".metainfo.xml": False,
}


def renderer(path):
    spec = importlib.util.spec_from_file_location("_menrva_selected_appstream", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.render


def selected_renderer(source):
    # The selected release checkout, not the workflow's current component,
    # owns the expected metadata. Before AppStream was introduced the
    # portable producer had neither component nor renderer.
    linux = source / "packaging/linux"
    producer = linux / "package.sh"
    render_path = linux / "appstream.py"
    component = linux / "menrva.metainfo.xml"
    declares = "appstream.py" in producer.read_text()
    if not declares and not any(p.exists() or p.is_symlink() for p in (render_path, component)):
        return None
    if not declares or not render_path.is_file() or not component.is_file():
        raise ValueError("incomplete selected source AppStream producer")
    return renderer(render_path)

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

class _TarReader:
    """Track the actual final logical TAR block while GzipFile validates framing."""
    def __init__(self, source):
        self.source = source
        self.zero_block = False

    def read(self, amount=-1):
        data = self.source.read(amount)
        self.zero_block = len(data) == tarfile.BLOCKSIZE and not any(data)
        return data

    def tell(self):
        return self.source.tell()

    def seek(self, *args):
        self.zero_block = False
        return self.source.seek(*args)


def inspect(archive,version,arch,*,selected_source=None):
    # A local repackaging caller can still admit an older pre-AppStream
    # archive, but a selected release source establishes whether the pair
    # must be present or absent. Any present pair is compared byte-for-byte.
    render = selected_renderer(selected_source) if selected_source is not None else None
    metadata = set()
    expected_root=f"menrva-{version}-linux-{arch}"
    if arch not in ARCH or archive.name!=expected_root+".tar.gz":raise ValueError("archive identity mismatch")
    required={"bin/menrva","lib/procraft/libprocraft_web_view.so","share/applications/procraft.desktop","share/mime/packages/procraft.xml"}
    required.update(f"share/doc/procraft/{x}" for x in ("LICENSE-MIT","LICENSE-APACHE","NOTICE","ATTRIBUTION.md"))
    required.update(f"share/icons/hicolor/{x}x{x}/apps/menrva.png" for x in EDGES)
    required.add("share/doc/procraft/papirus/README.md")
    seen=set();found=set();total=0
    # A matching digest authenticates the exact bytes, not valid gzip framing.
    # Explicitly drain the same compressed stream after genuine TAR end.
    with gzip.open(archive, "rb") as source:
        reader = _TarReader(source)
        with tarfile.open(fileobj=reader, mode="r:") as tf:
            for m in tf:
                name=m.name
                if name in seen or name.startswith("/") or any(x in ("",".","..") for x in name.split("/")) or name.split("/")[0]!=expected_root:
                    raise ValueError("unsafe or duplicate archive member")
                seen.add(name)
                if len(seen)>4096:raise ValueError("archive entry budget exceeded")
                if not(m.isdir() or (m.isreg() and not m.issparse())):raise ValueError("non-regular archive member")
                rel=name[len(expected_root)+1:]
                if rel in APPSTREAM and not m.isreg():
                    raise ValueError("non-regular archive AppStream metadata")
                if m.isdir():continue
                if rel in required and m.size == 0:
                    raise ValueError(f"empty required release payload: {rel}")
                found.add(rel);total+=m.size
                if total>1024**3:raise ValueError("archive budget exceeded")
                if rel in APPSTREAM:
                    if render is None:
                        if selected_source is not None:
                            raise ValueError("AppStream metadata absent from selected release source")
                        render = renderer(Path(__file__).with_name("appstream.py"))
                    expected = render(APPSTREAM[rel])
                    # Check the declared length before reading; the comparison
                    # allocates at most one selected-source metadata file.
                    if m.size != len(expected):
                        raise ValueError(f"archive AppStream metadata differs: {rel}")
                    with tf.extractfile(m) as f:
                        if f.read(len(expected)) != expected:
                            raise ValueError(f"archive AppStream metadata differs: {rel}")
                    metadata.add(rel)
                if rel in ("bin/menrva","lib/procraft/libprocraft_web_view.so"):
                    f=tf.extractfile(m);head=f.read(64)
                    if len(head)!=64 or head[:6]!=b"\x7fELF\x02\x01" or int.from_bytes(head[18:20],"little")!=ARCH[arch]:
                        raise ValueError("wrong ELF architecture")
            if not reader.zero_block or reader.tell() != tf.offset + tarfile.BLOCKSIZE:
                raise ValueError("missing release TAR end block")
        padding = 0
        for chunk in iter(lambda: source.read(64 * 1024), b""):
            padding += len(chunk)
            if padding > 1024**2 or chunk.strip(b"\0"):
                raise ValueError("invalid release TAR end padding")
        if padding < tarfile.BLOCKSIZE or padding % tarfile.BLOCKSIZE:
            raise ValueError("incomplete release TAR end padding")
    if not required.issubset(found):raise ValueError("required payload missing")
    if (metadata or (selected_source is not None and render is not None)) and metadata != APPSTREAM.keys():
        raise ValueError("missing legacy or modern archive AppStream metadata")
    return found


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--version", required=True)
    p.add_argument("--arch", choices=ARCH, required=True)
    p.add_argument("--archive", type=Path, required=True)
    p.add_argument("--checksums", type=Path, required=True)
    p.add_argument("--selected-source", type=Path, required=True)
    a = p.parse_args()
    receipt = checksum(a.checksums, a.archive)
    found = inspect(a.archive, a.version, a.arch, selected_source=a.selected_source)
    metadata = "exact legacy and modern" if APPSTREAM.keys() <= found else "pre-AppStream absence"
    print(f"Verified release archive {receipt}; selected source metadata: {metadata}")


if __name__ == "__main__":
    main()
