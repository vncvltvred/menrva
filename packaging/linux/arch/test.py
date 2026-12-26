#!/usr/bin/env python3
import importlib.util, subprocess
from pathlib import Path
p=Path(__file__).with_name("prepare.py")
spec=importlib.util.spec_from_file_location("prepare",p);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
assert m.pkgver("1.2.3")=="1.2.3"
assert m.pkgver("1.2.3-beta.2")=="1.2.3beta2"
assert m.pkgver("1.2.3-rc.1")=="1.2.3rc1"
for bad in ("1.2.3-nightly.20261226.1","v1.2.3","1.2.3-beta+1","1.2.3-unknown","1.2.3-rc;evil"):
    try:m.pkgver(bad)
    except ValueError:pass
    else:raise AssertionError(bad)
s=m.render("1.2.3-beta.2","a"*64)
assert "sha256sums=('"+'a'*64+"')" in s and "SKIP" not in s
assert "menrva-1.2.3-beta.2-linux-x86_64.tar.gz" in s
subprocess.run(["bash","-n"],input=s,text=True,check=True)
print("Arch generated PKGBUILD: version, checksum, exact source, Bash syntax passed.")
