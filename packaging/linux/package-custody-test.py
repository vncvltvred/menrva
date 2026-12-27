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

def deb_invocation_fixtures(base):
    """Actual --skip-build deb shell route; no native executable or packager."""
    version = "1.2.3-beta.2"
    suffixes = ("/usr/bin/menrva", "/usr/bin/procraft",
                "/usr/lib/procraft/libprocraft_web_view.so", "/usr/share/")

    def executable(path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        path.chmod(0o755)

    def attempt(label, component, relative, host_arch, valid=True, malformed_template=False):
        case = base / label
        checkout = case / ("source " + component if valid else "source")
        linux = checkout / "packaging/linux"
        linux.mkdir(parents=True)
        for file in ("package.sh", "nfpm-config.py", "nfpm.yaml", "procraft-launch",
                     "procraft.desktop", "procraft.xml", "appstream.py",
                     "menrva.metainfo.xml", "postinst.sh"):
            shutil.copyfile(P / file, linux / file)
        if malformed_template:
            template_path = linux / "nfpm.yaml"
            template_path.write_text(template_path.read_text().replace(
                '  - src: ${STAGE}/usr/bin/procraft\n', '  - src: /wrong/stage/procraft\n', 1))
        # Only tiny synthetic payloads, never copy or execute a compiled app.
        for file in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"):
            (checkout/file).write_text("fixture " + file)
        icon = checkout/"assets/app-icon/hicolor/32x32/apps/menrva.png"
        icon.parent.mkdir(parents=True); icon.write_bytes(b"synthetic icon")
        papirus = checkout/"assets/app-icon/papirus/README.md"
        papirus.parent.mkdir(parents=True); papirus.write_text("synthetic docs")

        target_name = "build " + component
        target = checkout / target_name if relative else case / target_name
        stage = target/"linux-package/root"
        release = target/"release"; release.mkdir(parents=True)
        original_app = release/"menrva"
        executable(original_app, """#!/bin/sh
set -eu
[ "$#" = 2 ] && [ "$1" = --verify-release ] || exit 91
printf '%s\n' "$2" >>"$VERIFY_MARKER"
[ "$2" = "$PROCRAFT_APP_VERSION" ] && exit 0
exit 78
""")
        binary_before = original_app.read_bytes()
        native = release/"libprocraft_web_view.so"
        native.write_bytes(b"synthetic webview")
        dist = case / ("dist " + component if valid else "dist")
        dist.mkdir()
        keep = dist/"existing"; keep.write_bytes(b"unchanged output")
        caller = case/"caller"; caller.mkdir()
        bin_dir = case/"mock-bin"; bin_dir.mkdir()
        marker = case/"nfpm-receipt.json"
        verify = case/"version-receipt"
        unexpected = case/"unexpected-tool"
        # Stop after recording the exact packager inputs; no DEB is produced.
        executable(bin_dir/"nfpm", """#!/usr/bin/env python3
import json, os, pathlib, sys
args = sys.argv[1:]
assert args[:2] == ["package", "-f"] and len(args) == 7
pathlib.Path(os.environ["NFPM_MARKER"]).write_text(json.dumps({
    "args": args, "cwd": os.getcwd(), "config": pathlib.Path(args[2]).read_text(),
    "version": os.environ["VERSION"], "arch": os.environ["NFPM_ARCH"],
    "app_version": os.environ["PROCRAFT_APP_VERSION"],
    "target": os.environ["CARGO_TARGET_DIR"],
}))
""")
        executable(bin_dir/"strip", "#!/bin/sh\nexit 0\n")
        executable(bin_dir/"desktop-file-validate", '#!/bin/sh\ntest -f "$1"\n')
        executable(bin_dir/"uname", '#!/bin/sh\n[ "$1" = -m ] || exit 92\nprintf "%s\\n" "$MOCK_ARCH"\n')
        for forbidden in ("cargo", "pkg-config", "curl", "appimagetool", "zsyncmake"):
            executable(bin_dir/forbidden, '#!/bin/sh\nprintf "%s\\n" "$0" >"$UNEXPECTED_TOOL"\nexit 93\n')
        env = {
            "PATH": str(bin_dir)+os.pathsep+os.defpath, "LANG": "C.UTF-8",
            "VERSION": version, "DIST": str(dist), "MOCK_ARCH": host_arch,
            "CARGO_TARGET_DIR": target_name if relative else str(target),
            "NFPM_MARKER": str(marker), "VERIFY_MARKER": str(verify),
            "UNEXPECTED_TOOL": str(unexpected),
        }
        result = subprocess.run(["bash", str(linux/"package.sh"), "--skip-build", "--formats", "deb"],
                                cwd=caller, env=env, capture_output=True, text=True, timeout=20)
        assert not unexpected.exists(), (label, result.stdout, result.stderr)
        assert verify.read_text().splitlines()==[version,version,version+"-mismatch"]
        assert original_app.read_bytes()==binary_before and native.read_bytes()==b"synthetic webview"
        assert {p.name:p.read_bytes() for p in dist.iterdir()}=={"existing":b"unchanged output"}
        if not valid:
            assert result.returncode != 0 and not marker.exists(), (label,result.stdout,result.stderr)
            assert not (target/"linux-package/nfpm.yaml").exists()
            return
        assert result.returncode == 0 and marker.is_file(), (label,result.stdout,result.stderr)
        record = json.loads(marker.read_text())
        arch = "x86_64" if host_arch == "x86_64" else "aarch64"
        assert record["args"] == ["package","-f",str(target/"linux-package/nfpm.yaml"),
                                  "-p","deb","-t",str(dist/f"menrva-{version}-linux-{arch}.deb")]
        assert record["cwd"] == str(checkout)
        assert record["version"] == record["app_version"] == version
        assert record["target"] == str(target)
        assert record["arch"] == ("amd64" if arch == "x86_64" else "arm64")

        # Decode the actual JSON-quoted YAML source scalars delivered to nfpm.
        # The pinned nfpm uses literal path matching when this flag is set.
        rendered = record["config"]
        assert [line for line in rendered.splitlines() if line.startswith("disable_globbing:")] == ["disable_globbing: true"]
        src = [json.loads(line.split("src: ",1)[1]) for line in rendered.splitlines() if "- src: " in line]
        assert src == [str(stage)+suffix for suffix in suffixes], (label,src)
        assert all(Path(p).is_file() for p in src[:3]) and Path(src[3]).is_dir()
        assert [line.strip() for line in rendered.splitlines() if line.strip().startswith("dst: ")] == [
            "dst: "+suffix for suffix in suffixes]
        assert [line.strip() for line in rendered.splitlines() if line.strip().startswith("type: ")] == ["type: tree"]
        assert (stage/"usr/share/applications/procraft.desktop").read_bytes()==(P/"procraft.desktop").read_bytes()
        assert (stage/"usr/share/mime/packages/procraft.xml").read_bytes()==(P/"procraft.xml").read_bytes()
        assert (stage/"usr/share/icons/hicolor/32x32/apps/procraft.png").read_bytes()==icon.read_bytes()

    for label, component, relative, arch in (
        ("ampersand", "photo & ink", True, "x86_64"),
        ("delimiter", "a|b", False, "aarch64"),
        ("quote-backslash", 'quote" \\ path', True, "x86_64"),
        ("unicode", "彩墨🎨", False, "aarch64"),
        ("literal-glob", "[ink]{a,b}*?", True, "x86_64"),
        ("dollar-colon", "${VERSION}: paint # note", False, "arm64"),
    ):
        attempt(label, component, relative, arch)
    attempt("newline", "bad\nname", True, "x86_64", valid=False)
    attempt("carriage", "bad\rname", False, "x86_64", valid=False)
    attempt("malformed-template", "ordinary", True, "x86_64", valid=False, malformed_template=True)
    print("Actual DEB shell invocation: six literal-path and three pre-nFPM refusal fixtures passed (stub packager only).")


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
        deb_invocation_fixtures(t/"deb-fixtures")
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
