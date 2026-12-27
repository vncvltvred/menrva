#!/usr/bin/env python3
"""Offline package selection, staged YAML and Nix receipt publication fixtures."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import importlib.util
import shutil
import xml.etree.ElementTree as ET

P = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("nfpm_config", P/"nfpm-config.py")
config = importlib.util.module_from_spec(spec)
spec.loader.exec_module(config)

def main():
    template = (P/"nfpm.yaml").read_text()
    # nFPM writes homepage to the binary DEB control record; WiX writes these
    # three product links to Windows' installed-program metadata. The legacy
    # package/upgrade identity and upstream attribution are separate contracts.
    repo = "https://github.com/vncvltvred/menrva"
    assert [line for line in template.splitlines() if line.startswith("homepage:")] == [f"homepage: {repo}"]
    wix = ET.parse(P.parent/"windows/procraft.wxs").getroot()
    ns = {"w": "http://wixtoolset.org/schemas/v4/wxs"}
    package = wix.find("w:Package", ns)
    for key, value in {"ARPURLINFOABOUT": repo, "ARPURLUPDATEINFO": repo+"/releases",
                       "ARPHELPLINK": repo+"/issues"}.items():
        assert [p.get("Value") for p in package.findall(f'w:Property[@Id="{key}"]', ns)] == [value]
    for stage in ("/tmp/photo & ink", "/tmp/a|b", '/tmp/"quote" \\ slash', "/tmp/彩墨🎨"):
        output = config.render(template, stage)
        paths = [json.loads(x.split("src: ",1)[1]) for x in output.splitlines() if "- src: " in x]
        assert len(paths) == 4 and all(x.startswith(stage+"/usr/") for x in paths)
    for bad in ("relative", "/tmp/bad\nname", "/tmp/bad\rname"):
        try: config.render(template,bad)
        except ValueError: pass
        else: raise AssertionError(bad)
    with tempfile.TemporaryDirectory() as temp:
        t=Path(temp)
        env=dict(os.environ, DIST=str(t/"dist"), CARGO_TARGET_DIR=str(t/"target"))
        for formats in ("", "   ", "rpm", "deb rpm", "deb deb", "tar\nappimage", "a*"):
            r=subprocess.run(["bash",str(P/"package.sh"),"--skip-build","--formats",formats], env=env, capture_output=True)
            assert r.returncode==2,(formats,r.returncode,r.stderr)
            assert not (t/"dist").exists() and not (t/"target").exists()
        script=t/"update.sh"
        shutil.copyfile(P.parent/"nix/update.sh",script)
        receipt=t/"release.json"
        receipt.write_bytes(b"previous receipt")
        mock=t/"curl"
        mock.write_text("#!/bin/sh\ncat \"$CHECKSUM_FIXTURE\"\n"); mock.chmod(0o755)
        sums=t/"checksums"
        old="a"*64+"  procraft-1.2.3-linux-x86_64.tar.gz\n"+"b"*64+"  procraft-1.2.3-linux-aarch64.tar.gz\n"
        new="c"*64+"  menrva-1.2.3-linux-x86_64.tar.gz\n"+"d"*64+"  menrva-1.2.3-linux-aarch64.tar.gz\n"
        env=dict(os.environ, PATH=str(t)+os.pathsep+os.defpath,CHECKSUM_FIXTURE=str(sums))
        def run(tag="v1.2.3"): return subprocess.run(["bash",str(script),tag],env=env,capture_output=True)
        sums.write_text(old)
        assert run().returncode==0
        assert json.loads(receipt.read_text())["assetStem"]=="procraft"
        original=receipt.read_bytes()
        for invalid in (old+old,new.splitlines()[0]+"\n", old.replace("a"*64,"z"*64)):
            sums.write_text(invalid)
            assert run().returncode and receipt.read_bytes()==original
        for tag in ("1.2.3", "v1.2.3-beta[12]", "v1.2.3-beta+1"):
            assert run(tag).returncode and receipt.read_bytes()==original
        sums.write_text(new)
        mv=t/"mv"; mv.write_text("#!/bin/sh\nexit 7\n"); mv.chmod(0o755)
        assert run().returncode and receipt.read_bytes()==original
        assert not list(t.glob(".release.json.*"))
        mv.unlink()
        assert run().returncode==0
        assert json.loads(receipt.read_text())["assetStem"]=="menrva"
        target=t/"foreign"; target.write_bytes(b"foreign bytes")
        receipt.unlink();receipt.symlink_to(target)
        assert run().returncode and receipt.is_symlink() and target.read_bytes()==b"foreign bytes"
    print("Passed DEB/MSI product-link checks, four path cases, three unsafe paths, seven invalid selections, and ten isolated Nix custody cases.")

if __name__=="__main__": main()
