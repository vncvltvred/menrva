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


def cargo_artifact_fixtures(base):
    """Actual fresh package shell route with synthetic Cargo reports and ELF headers."""
    version = "1.2.3-beta.2"
    app_name = "menrva"
    web_name = "libprocraft_web_view.so"
    finish = {"reason": "build-finished", "success": True}

    def put(path, content):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    def executable(path, content):
        put(path, content.encode())
        path.chmod(0o755)

    def elf(arch, role, label):
        header = bytearray(64)
        header[:7] = b"\x7fELF\x02\x01\x01"
        header[16:18] = (2 if role == "app" else 3).to_bytes(2, "little")
        header[18:20] = (62 if arch == "x86_64" else 183).to_bytes(2, "little")
        header[20:24] = (1).to_bytes(4, "little")
        header[52:54] = (64).to_bytes(2, "little")
        return bytes(header) + label.encode()

    def attempt(label, arch, *, allowed=False, native_directory=False,
                cached=False, relative=False, host_arch=None, default_target=False):
        case = base / f"{arch}-{label}"
        checkout = case / ('source & 彩墨' if relative else "source")
        linux = checkout / "packaging/linux"
        linux.mkdir(parents=True)
        for name in ("package.sh", "cargo-artifacts.py", "nfpm-config.py", "nfpm.yaml",
                     "procraft-launch", "procraft.desktop", "procraft.xml", "appstream.py",
                     "menrva.metainfo.xml", "postinst.sh"):
            shutil.copyfile(P / name, linux / name)
        for name in ("desktop/Cargo.toml", "desktop/src/main.rs",
                     "desktop/web-view/Cargo.toml", "desktop/web-view/src/lib.rs",
                     "desktop/build.rs", "foreign/Cargo.toml",
                     "LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md",
                     "assets/app-icon/hicolor/32x32/apps/menrva.png",
                     "assets/app-icon/papirus/README.md"):
            put(checkout / name, b"fixture")
        target = checkout / ("target" if default_target else "build & 彩墨") if relative or default_target else case / "target"
        triple = f"{arch}-unknown-linux-gnu"
        current = target / (triple + "/release" if not native_directory else "release")
        old = target / ("release" if not native_directory else triple + "/release")
        app, web = current / app_name, current / web_name
        stale_app, stale_web = old / app_name, old / web_name
        app_bytes, web_bytes = elf(arch, "app", "new"), elf(arch, "web", "new")
        stale_app_bytes, stale_web_bytes = elf(arch, "app", "old"), elf(arch, "web", "old")
        for path, data in ((app, app_bytes), (web, web_bytes),
                           (stale_app, stale_app_bytes), (stale_web, stale_web_bytes)):
            put(path, data)
            path.chmod(0o755 if path.name == app_name else 0o644)
        put(current / "libprocraft_web_view.rlib", b"rlib fixture")
        work = target / "linux-package"
        keep = work / "previous"
        put(keep, b"previous work")
        dist = case / "dist"
        put(dist / "existing", b"untouched release output")
        report = case / "cargo-report.jsonl"
        log = case / "install.jsonl"
        build = case / "built"
        verify = case / "verified"
        packaged = case / "packaged"
        caller = case / "caller"
        caller.mkdir()
        bin_dir = case / "mock-bin"
        bin_dir.mkdir()

        def message(owner, source, name, kinds, files, exe):
            return {"reason": "compiler-artifact", "package_id": "opaque fixture",
                    "manifest_path": str(checkout / owner),
                    "target": {"name": name, "src_path": str(checkout / source),
                               "kind": kinds, "crate_types": kinds},
                    "profile": {"test": False}, "fresh": cached,
                    "filenames": [str(path) for path in files],
                    "executable": str(exe) if exe is not None else None}

        a = message("desktop/Cargo.toml", "desktop/src/main.rs", app_name, ["bin"], [app], app)
        b = message("desktop/web-view/Cargo.toml", "desktop/web-view/src/lib.rs",
                    "procraft_web_view", ["cdylib", "rlib"],
                    [web, current / "libprocraft_web_view.rlib"], None)
        incidental = message("desktop/Cargo.toml", "desktop/build.rs", "build-script-build",
                             ["custom-build"], [target / "not-selected"], None)
        dependency = message("foreign/Cargo.toml", "desktop/src/main.rs", app_name,
                             ["bin"], [stale_app], stale_app)
        lines = ["ordinary proc-macro output", json.dumps({"note": "incidental JSON"}),
                 incidental, dependency, a, b, finish]
        cargo_status = 0

        def new_app(path):
            a["filenames"] = [str(path)]
            a["executable"] = str(path)

        def new_web(path):
            b["filenames"] = [str(path)]

        if label == "missing-app":
            lines.remove(a)
        elif label == "missing-web":
            lines.remove(b)
        elif label == "foreign-web-manifest":
            b["manifest_path"] = str(checkout / "foreign/Cargo.toml")
        elif label == "wrong-app-source":
            a["target"]["src_path"] = str(checkout / "desktop/build.rs")
        elif label == "wrong-app-kind":
            a["target"]["kind"] = ["example"]
        elif label == "wrong-web-kind":
            b["target"]["kind"] = ["rlib"]
        elif label == "wrong-web-types":
            b["target"]["crate_types"] = ["dylib", "rlib"]
        elif label == "test-artifact":
            a["profile"]["test"] = True
        elif label == "fresh-unknown":
            del b["fresh"]
        elif label == "wrong-executable":
            a["executable"] = str(stale_app)
        elif label == "null-executable":
            a["executable"] = None
        elif label == "web-executable":
            b["executable"] = str(web)
        elif label == "missing-cdylib":
            b["filenames"] = [str(current / "libprocraft_web_view.rlib")]
        elif label == "duplicate-cdylib":
            b["filenames"].append(str(web))
        elif label == "duplicate-app":
            lines.insert(-1, a)
        elif label == "duplicate-field":
            lines[-2] = json.dumps(b)[:-1] + ', "fresh": true}'
        elif label == "missing-finish":
            lines.pop()
        elif label == "failed-finish":
            lines[-1] = {"reason": "build-finished", "success": False}
        elif label == "duplicate-finish":
            lines.append(finish)
        elif label == "late-artifact":
            lines.append(a)
        elif label == "invalid-json":
            lines.insert(-1, '{"reason":"compiler-artifact"')
        elif label == "cargo-failed":
            cargo_status = 101
        elif label == "foreign-directory":
            other = case / "foreign" / "release" / web_name
            put(other, web_bytes)
            new_web(other)
        elif label == "relative-path":
            new_app(Path("release") / app_name)
        elif label == "debug-output":
            other = target / triple / "debug" / web_name
            put(other, web_bytes)
            new_web(other)
        elif label == "dependency-output":
            other = current / "deps" / web_name
            put(other, web_bytes)
            new_web(other)
        elif label == "different-triple":
            new_web(stale_web)
        elif label == "work-output":
            other = work / "release" / web_name
            put(other, web_bytes)
            new_web(other)
        elif label == "wrong-filename":
            other = current / "other.so"
            put(other, web_bytes)
            new_web(other)
        elif label == "linked-output":
            web.unlink()
            web.symlink_to(stale_web)
        elif label == "missing-output":
            web.unlink()
        elif label == "directory-output":
            web.unlink()
            web.mkdir()
        elif label == "not-executable":
            app.chmod(0o644)
        elif label == "wrong-machine":
            web.write_bytes(elf("aarch64" if arch == "x86_64" else "x86_64", "web", "wrong"))
        elif label == "wrong-app-machine":
            app.write_bytes(elf("aarch64" if arch == "x86_64" else "x86_64", "app", "wrong"))
        elif label == "wrong-elf-type":
            web.write_bytes(elf(arch, "app", "not library"))
        elif label == "wrong-elf-class":
            app.write_bytes(app_bytes[:4] + b"\x01" + app_bytes[5:])
        elif label == "wrong-elf-data":
            web.write_bytes(web_bytes[:5] + b"\x02" + web_bytes[6:])
        elif label == "truncated-elf":
            web.write_bytes(web_bytes[:20])
        elif label == "pie":
            app_bytes = elf(arch, "web", "new PIE")
            app.write_bytes(app_bytes)

        report.write_text("\n".join(row if isinstance(row, str) else json.dumps(row)
                                     for row in lines) + "\n")
        executable(bin_dir / "cargo", """#!/usr/bin/env python3
import os, pathlib, sys
assert sys.argv[1:] == ["build", "--release", "--locked", "-p", "menrva-desktop",
                        "-p", "menrva-web-view", "--message-format=json,json-render-diagnostics"]
assert pathlib.Path.cwd() == pathlib.Path(os.environ["MOCK_SOURCE"])
assert os.environ["CARGO_TARGET_DIR"] == os.environ["MOCK_TARGET"]
pathlib.Path(os.environ["MOCK_BUILT"]).write_text("one current Cargo invocation")
print(pathlib.Path(os.environ["MOCK_REPORT"]).read_text(), end="")
raise SystemExit(int(os.environ["MOCK_CARGO_STATUS"]))
""")
        executable(bin_dir / "pkg-config", '#!/bin/sh\n[ "$*" = "--exists webkit2gtk-4.1" ]\n')
        # No compiled app is executed. The install stub records actual
        # paths/bytes, then substitutes a harmless test-only verifier at
        # the staged executable boundary so the complete packaging route runs.
        executable(bin_dir / "install", """#!/usr/bin/env python3
import json, os, pathlib, subprocess, sys
args = sys.argv[1:]
src, dst = pathlib.Path(args[-2]), pathlib.Path(args[-1])
if str(dst).endswith("/usr/bin/menrva") or str(dst).endswith("/usr/lib/procraft/libprocraft_web_view.so"):
    with pathlib.Path(os.environ["MOCK_INSTALL"]).open("a") as log:
        log.write(json.dumps([str(src), src.read_bytes().hex()]) + "\\n")
if str(dst).endswith("/usr/bin/menrva"):
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_text('#!/bin/sh\\n[ "$1" = --verify-release ] || exit 90\\nprintf "%s\\\\n" "$2" >>"$MOCK_VERIFY"\\n[ "$2" = "$PROCRAFT_APP_VERSION" ] && exit 0\\nexit 78\\n')
    dst.chmod(0o755)
else:
    subprocess.run(["/usr/bin/install", *args], check=True)
""")
        executable(bin_dir / "nfpm", """#!/usr/bin/env python3
import os, pathlib, sys
assert sys.argv[1:3] == ["package", "-f"]
pathlib.Path(os.environ["MOCK_PACKAGED"]).write_text("package inputs admitted")
""")
        executable(bin_dir / "strip", "#!/bin/sh\nexit 0\n")
        executable(bin_dir / "desktop-file-validate", '#!/bin/sh\ntest -f "$1"\n')
        executable(bin_dir / "uname", '#!/bin/sh\n[ "$1" = -m ] || exit 90\nprintf "%s\\n" "$MOCK_ARCH"\n')
        env = {
            "PATH": str(bin_dir) + os.pathsep + os.defpath, "LANG": "C.UTF-8",
            "VERSION": version, "DIST": str(dist),
            "MOCK_ARCH": host_arch or arch, "MOCK_SOURCE": str(checkout),
            "MOCK_TARGET": str(target), "MOCK_REPORT": str(report),
            "MOCK_CARGO_STATUS": str(cargo_status), "MOCK_BUILT": str(build),
            "MOCK_INSTALL": str(log), "MOCK_VERIFY": str(verify),
            "MOCK_PACKAGED": str(packaged),
        }
        if not default_target:
            env["CARGO_TARGET_DIR"] = target.name if relative else str(target)
        if not native_directory:
            env["CARGO_BUILD_TARGET"] = triple
        result = subprocess.run(["bash", str(linux / "package.sh"), "--formats", "deb"],
                                cwd=caller, env=env, capture_output=True, text=True, timeout=20)
        assert (result.returncode == 0) == allowed, (label, result.stdout, result.stderr)
        assert build.read_text() == "one current Cargo invocation"
        assert stale_app.read_bytes() == stale_app_bytes and stale_web.read_bytes() == stale_web_bytes
        assert (dist / "existing").read_bytes() == b"untouched release output"
        if allowed:
            records = [json.loads(line) for line in log.read_text().splitlines()]
            assert records == [[str(app), app_bytes.hex()], [str(web), web_bytes.hex()]], records
            assert verify.read_text().splitlines() == [version, version, version + "-mismatch"]
            assert (work / "root/usr/lib/procraft" / web_name).read_bytes() == web_bytes
            assert packaged.read_text() == "package inputs admitted"
            assert app.read_bytes() == app_bytes and web.read_bytes() == web_bytes
        else:
            assert keep.read_bytes() == b"previous work" and not log.exists()
            assert not verify.exists() and not packaged.exists()

    cases = 0
    for arch in ("x86_64", "aarch64"):
        for label, settings in (
            ("host", {"native_directory": True, "default_target": True}),
            ("configured-target", {"relative": True}),
            ("cached-target", {"cached": True}),
            ("pie", {}),
        ):
            attempt(label, arch, allowed=True, **settings)
            cases += 1
        for label in (
            "missing-app", "missing-web", "foreign-web-manifest", "wrong-app-source", "wrong-app-kind",
            "wrong-web-kind", "wrong-web-types", "test-artifact", "fresh-unknown", "wrong-executable",
            "null-executable", "web-executable", "missing-cdylib", "duplicate-cdylib", "duplicate-app",
            "duplicate-field", "missing-finish", "failed-finish", "duplicate-finish", "late-artifact",
            "invalid-json", "cargo-failed", "foreign-directory", "relative-path", "debug-output",
            "dependency-output", "different-triple", "work-output", "wrong-filename", "linked-output",
            "missing-output", "directory-output", "not-executable", "wrong-machine", "wrong-app-machine",
            "wrong-elf-type", "wrong-elf-class", "wrong-elf-data", "truncated-elf",
        ):
            attempt(label, arch)
            cases += 1
    attempt("arm64-alias", "aarch64", host_arch="arm64", allowed=True)
    cases += 1
    print(f"Actual Linux fresh Cargo output admission: {cases} mocked build/pack cases; "
          "current output pair selected, stale files and refused stages preserved.")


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
        cargo_artifact_fixtures(t/"cargo-fixtures")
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
