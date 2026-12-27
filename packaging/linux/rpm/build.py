#!/usr/bin/env python3
"""Build a native binary RPM pair from one verified Menrva release tarball."""
import argparse, hashlib, os, platform, re, shutil, subprocess, tarfile, tempfile
from pathlib import Path, PurePosixPath

import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from release_input import ARCH, EDGES, checksum, digest, inspect

RPM_NAMES = {"menrva", "menrva-webview"}
# EPOCHNUM normalizes absent and explicit zero epochs. The Menrva recipe
# deliberately has no nonzero epoch; it must not acquire one in a rebuild.
RPM_QUERY = r"%{NAME}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}\t%{ARCH}\n"

def version_info(version):
    m=re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-[A-Za-z0-9-]+(?:\.[A-Za-z0-9]+)*)?",version)
    if not m or len(version)>128:raise ValueError("invalid release version")
    return version.replace("-","~",1).replace("-",".")

def query_rows(command):
    rows = [tuple(line.split("\t")) for line in subprocess.check_output(command, text=True).splitlines()]
    if any(len(row) != 5 or not all(row) for row in rows):
        raise ValueError("malformed RPM header query")
    return rows


def expected_release(spec, options, version, arch):
    # Query the selected spec with the very same target and macro definitions
    # that the build will use. Do not assume a Fedora or openSUSE dist suffix.
    rows = query_rows(["rpmspec", "-q", "--rpms", "--qf", RPM_QUERY, *options, str(spec)])
    if len(rows) != 2 or {row[0] for row in rows} != RPM_NAMES:
        raise ValueError("spec does not describe the expected RPM pair")
    releases = {release for _, _, _, release, _ in rows}
    if (len(releases) != 1 or
            any(epoch != "0" or ver != version or target != arch
                for _, epoch, ver, _, target in rows) or
            not re.fullmatch(r"[A-Za-z0-9._+~^]+", rows[0][3])):
        raise ValueError("unexpected RPM spec epoch, version, release or architecture")
    return rows[0][3]


def verify_rpm_pair(paths, version, release, arch):
    if len(paths) != 2:
        raise ValueError("incomplete RPM pair")
    names = set()
    for f in paths:
        rows = query_rows(["rpm", "-qp", "--qf", RPM_QUERY, str(f)])
        if len(rows) != 1:
            raise ValueError("expected exactly one RPM package header")
        name, epoch, ver, rel, target = rows[0]
        if (name in names or name not in RPM_NAMES or
                (epoch, ver, rel, target) != ("0", version, release, arch)):
            raise ValueError(f"unexpected RPM header: {f.name}")
        expected = f"{name}-{version}-{release}.{arch}.rpm"
        if f.name != expected:
            raise ValueError(f"unexpected RPM filename: {f.name}; expected {expected}")
        names.add(name)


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
        options=["--target",a.arch,"--define",f"_topdir {top}","--define",f"artifact_version {a.version}","--define",f"artifact_arch {a.arch}","--define",f"package_version {v}"]
        release = expected_release(spec, options, v, a.arch)
        subprocess.run(["rpmbuild", "-bb", *options, str(spec)], check=True)
        paths=sorted((top/"RPMS").rglob("*.rpm"))
        verify_rpm_pair(paths, v, release, a.arch)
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
