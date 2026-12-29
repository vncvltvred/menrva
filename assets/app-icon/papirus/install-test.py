#!/usr/bin/env python3
"""Isolated create-only publication and failure custody fixtures."""
import importlib.util
import os
from pathlib import Path
import tempfile
from unittest.mock import patch

spec=importlib.util.spec_from_file_location("papirus_install",Path(__file__).with_name("install.py"))
module=importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
data=b'<svg xmlns="http://www.w3.org/2000/svg"/>'
real_link=os.link

with tempfile.TemporaryDirectory() as td:
    root=Path(td)
    for case in ("clean","competing-second","replaced-first","modified-first","write-failure"):
        folder=root/case
        first=folder/"first.svg";second=folder/"second.svg"
        def link(src,dst):
            assert Path(src).read_bytes()==data
            if Path(dst)==second:
                if case=="competing-second":
                    second.write_bytes(b"foreign second")
                elif case=="replaced-first":
                    replacement=folder/"replacement"
                    replacement.write_bytes(b"foreign first")
                    replacement.replace(first)
                    raise OSError("fixture later link refused")
                elif case=="modified-first":
                    first.write_bytes(b"edited by another writer")
                    raise OSError("fixture later link refused")
            return real_link(src,dst)
        real_fsync=os.fsync
        calls=0
        def fsync(fd):
            global calls
            calls+=1
            if case=="write-failure" and calls==2:
                raise OSError("fixture write flush refused")
            return real_fsync(fd)
        with patch.object(module.os,"link",link),patch.object(module.os,"fsync",fsync):
            try:
                count=module.install_files([(first,data),(second,data)])
            except OSError:
                assert case!="clean"
            else:
                assert case=="clean" and count==2
        expected={"replaced-first":b"foreign first","modified-first":b"edited by another writer"}.get(case,data)
        assert first.read_bytes()==expected
        if case=="clean": assert second.read_bytes()==data
        elif case=="competing-second": assert second.read_bytes()==b"foreign second"
        else: assert not second.exists()
        assert not list(folder.glob(".menrva-icon-*"))
    existing=root/"existing.svg";existing.write_bytes(b"original")
    before=existing.stat().st_ino
    try:module.install_files([(existing,data)])
    except FileExistsError:pass
    else:raise AssertionError("occupied target replaced")
    assert existing.read_bytes()==b"original" and existing.stat().st_ino==before
print("Six actual isolated Papirus publication and failure custody cases passed.")
