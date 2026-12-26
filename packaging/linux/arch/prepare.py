#!/usr/bin/env python3
"""Emit exact-checksum PKGBUILD and private local source archive for native makepkg."""
import argparse,re,shutil,sys
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from release_input import checksum,digest,inspect

def pkgver(version):
    m=re.fullmatch(r"((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))(?:-([0-9A-Za-z-]+)(?:\.([1-9][0-9]*))?)?",version)
    if not m or len(version)>128 or "nightly" in version.lower():raise ValueError("stable or ordinary prerelease required; nightly not admitted")
    core,label,ordinal=m.groups()
    if label and not re.fullmatch(r"(?:alpha|beta|rc)[A-Za-z0-9]*",label,re.I):raise ValueError("unsupported prerelease ordering for Arch")
    return core+(label.lower()+(ordinal or "") if label else "")

def render(version,sha):
    if not re.fullmatch(r"[0-9a-f]{64}",sha):raise ValueError("invalid checksum")
    v=pkgver(version)
    text=Path(__file__).with_name("PKGBUILD.in").read_text()
    for key,val in (("@VERSION@",version),("@PKGVER@",v),("@SHA256@",sha)):text=text.replace(key,val)
    if "@" in text:raise ValueError("unresolved template")
    return text

def main():
    p=argparse.ArgumentParser();p.add_argument("--version",required=True);p.add_argument("--archive",type=Path,required=True);p.add_argument("--checksums",type=Path,required=True);p.add_argument("--out",type=Path);p.add_argument("--check",action="store_true")
    a=p.parse_args();v=pkgver(a.version);sha=checksum(a.checksums,a.archive);inspect(a.archive,a.version,"x86_64");source=render(a.version,sha)
    if a.check:print("Arch input verified:",v,sha);return
    if not a.out:raise ValueError("distinct output directory required")
    a.out.mkdir(parents=True,exist_ok=False)
    dst=a.out/a.archive.name;shutil.copyfile(a.archive,dst)
    if digest(dst)!=sha:raise ValueError("staged archive changed")
    (a.out/"PKGBUILD").write_text(source)
    print("Generated verified PKGBUILD",v)
if __name__=="__main__":main()
