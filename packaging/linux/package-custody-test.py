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

# The nFPM stub builds a genuine small DEB via dpkg-deb, without installing
# it or executing any of its files. Its expected versions are test-owned
# constants, not computed by the producer admission helper.
DEB_FIXTURE = r'''
import hashlib, json, os, pathlib, shutil, subprocess, sys, tempfile
args = sys.argv[1:]
assert args[:2] == ["package", "-f"] and len(args) == 7
assert args[3:6] == ["-p", "deb", "-t"]
config = pathlib.Path(args[2]).read_text()
sources = [json.loads(line.split("src: ", 1)[1]) for line in config.splitlines()
           if "- src: " in line]
stage = pathlib.Path(sources[0]).parents[2]
output = pathlib.Path(args[6])
mutation = os.environ.get("MOCK_DEB_MUTATION", "")
receipt = os.environ.get("MOCK_DEB_PRODUCER")
if receipt:
    pathlib.Path(receipt).write_text(str(output))
if mutation == "no-output":
    raise SystemExit(0)
if mutation == "bad-output":
    output.write_bytes(b"not a Debian package")
    raise SystemExit(0)
if mutation == "directory-output":
    output.mkdir()
    raise SystemExit(0)
if mutation == "symlink-output":
    output.symlink_to(pathlib.Path(os.environ["MOCK_DEB_PREVIOUS"]))
    raise SystemExit(0)
if mutation == "producer-fail":
    raise SystemExit(7)
expected_version = os.environ.get("MOCK_DEB_VERSION", "1.2.3~beta.2-1")
arch = os.environ["NFPM_ARCH"]
control_fields = {
    "Package": "procraft", "Version": expected_version, "Architecture": arch,
    "Homepage": "https://github.com/vncvltvred/menrva",
    "Maintainer": "Fixture <fixture@example.invalid>", "Description": "Fixture package",
}
if mutation == "wrong-package":
    control_fields["Package"] = "other"
elif mutation == "wrong-version":
    control_fields["Version"] = "1.2.2-1"
elif mutation == "wrong-release":
    control_fields["Version"] = expected_version.rsplit("-", 1)[0] + "-2"
elif mutation == "wrong-epoch":
    control_fields["Version"] = "1:" + expected_version
elif mutation == "wrong-arch":
    control_fields["Architecture"] = "arm64" if arch == "amd64" else "amd64"
elif mutation == "all-arch":
    control_fields["Architecture"] = "all"
elif mutation == "wrong-homepage":
    control_fields["Homepage"] = "https://example.invalid/"
elif mutation == "missing-homepage":
    del control_fields["Homepage"]
with tempfile.TemporaryDirectory(prefix="fixture-deb-tree-", dir=output.parent) as td:
    tree = pathlib.Path(td) / "tree"
    shutil.copytree(stage, tree, symlinks=True)
    scripts = {"postinst": pathlib.Path("packaging/linux/postinst.sh").read_bytes(),
               "postrm": pathlib.Path("packaging/linux/postinst.sh").read_bytes()}
    # Independent fixture representation of the pinned recipe's explicit
    # modes and its default tree umask.
    for path in (tree / "usr").rglob("*"):
        if path.is_file() and not path.is_symlink():
            path.chmod(path.stat().st_mode & 0o7777 & ~0o002)
    for name, mode in (("usr/bin/menrva", 0o755), ("usr/bin/procraft", 0o755),
                       ("usr/lib/procraft/libprocraft_web_view.so", 0o644)):
        (tree / name).chmod(mode)

    def alter(path):
        data = path.read_bytes()
        assert data
        path.write_bytes(bytes([data[0] ^ 1]) + data[1:])

    if mutation in ("wrong-app", "wrong-compat", "wrong-library", "wrong-desktop"):
        names = {"wrong-app": "usr/bin/menrva", "wrong-compat": "usr/bin/procraft",
                 "wrong-library": "usr/lib/procraft/libprocraft_web_view.so",
                 "wrong-desktop": "usr/share/applications/procraft.desktop"}
        alter(tree / names[mutation])
    elif mutation == "missing-mime":
        (tree / "usr/share/mime/packages/procraft.xml").unlink()
    elif mutation == "extra-file":
        (tree / "usr/share/other").write_bytes(b"foreign")
    elif mutation == "extra-directory":
        (tree / "usr/share/extra-dir").mkdir()
    elif mutation == "linked-compat":
        (tree / "usr/bin/procraft").unlink()
        (tree / "usr/bin/procraft").symlink_to("menrva")
    elif mutation == "wrong-app-mode":
        (tree / "usr/bin/menrva").chmod(0o644)
    elif mutation == "wrong-share-mode":
        (tree / "usr/share/applications/procraft.desktop").chmod(0o755)
    elif mutation in ("private-directory", "writable-directory", "setgid-directory"):
        modes = {"private-directory": 0o700, "writable-directory": 0o777,
                 "setgid-directory": 0o2755}
        (tree / "usr/share/empty").chmod(modes[mutation])
    elif mutation == "stage-changed":
        alter(stage / "usr/bin/procraft")
        alter(tree / "usr/bin/procraft")
    control = tree / "DEBIAN"
    control.mkdir()
    text = "".join(f"{key}: {value}\n" for key, value in control_fields.items())
    if mutation == "duplicate-version":
        text += f"Version: {expected_version}\n"
    (control / "control").write_text(text)
    for name, data in scripts.items():
        if mutation == "missing-postrm" and name == "postrm":
            continue
        p = control / name
        p.write_bytes(data + b"# extra\n" if mutation == "wrong-postinst" and name == "postinst" else data)
        p.chmod(0o644 if mutation == "wrong-postmode" and name == "postrm" else 0o755)
    if mutation == "extra-postscript":
        p = control / "preinst"
        p.write_text("#!/bin/sh\nexit 0\n")
        p.chmod(0o755)
    lines = []
    for path in sorted((tree / "usr").rglob("*")):
        if path.is_file() and not path.is_symlink():
            digest = hashlib.md5(path.read_bytes(), usedforsecurity=False).hexdigest()
            lines.append(f"{digest}  {path.relative_to(tree).as_posix()}\n")
    if mutation != "missing-md5":
        if mutation == "wrong-md5":
            lines[0] = "0" * 32 + lines[0][32:]
        (control / "md5sums").write_text("".join(lines))
    command = ["dpkg-deb", "-Zgzip", "--root-owner-group"]
    if mutation in ("duplicate-version", "wrong-postmode"):
        command.append("--nocheck")
    subprocess.run([*command, "--build", str(tree), str(output)], check=True)
if mutation == "producer-invalid-status":
    raise SystemExit(7)
'''


def deb_invocation_fixtures(base):
    """Actual --skip-build Debian route with a real synthetic package, no install."""
    version = "1.2.3-beta.2"
    suffixes = ("/usr/bin/menrva", "/usr/bin/procraft",
                "/usr/lib/procraft/libprocraft_web_view.so", "/usr/share/")

    def executable(path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        path.chmod(0o755)

    def attempt(label, component, relative, host_arch, valid=True, malformed_template=False, caller_umask=0o077):
        case = base / label
        checkout = case / ("source " + component if valid else "source")
        linux = checkout / "packaging/linux"
        linux.mkdir(parents=True)
        for file in ("package.sh", "cargo-artifacts.py", "deb-package.py", "nfpm-config.py", "nfpm.yaml", "procraft-launch",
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
        for edge in (16,24,48,64,128,256,512):
            asset=checkout/f"assets/app-icon/hicolor/{edge}x{edge}/apps/menrva.png"
            asset.parent.mkdir(parents=True);asset.write_bytes(b"synthetic icon")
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
        # Record actual packager inputs, then produce a tiny real fixture DEB.
        executable(bin_dir/"nfpm", """#!/usr/bin/env python3
import json, os, pathlib, sys
# Model nFPM control headers independently of the caller umask.
os.umask(0o022)
args = sys.argv[1:]
assert args[:2] == ["package", "-f"] and len(args) == 7
pathlib.Path(os.environ["NFPM_MARKER"]).write_text(json.dumps({
    "args": args, "cwd": os.getcwd(), "config": pathlib.Path(args[2]).read_text(),
    "version": os.environ["VERSION"], "arch": os.environ["NFPM_ARCH"],
    "app_version": os.environ["PROCRAFT_APP_VERSION"],
    "target": os.environ["CARGO_TARGET_DIR"],
}))
""" + DEB_FIXTURE)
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
                                cwd=caller, env=env, capture_output=True, text=True, timeout=20, umask=caller_umask)
        assert not unexpected.exists(), (label, result.stdout, result.stderr)
        assert verify.read_text().splitlines()==[version,version,version+"-mismatch"]
        assert original_app.read_bytes()==binary_before and native.read_bytes()==b"synthetic webview"
        assert (dist / "existing").read_bytes() == b"unchanged output"
        if not valid:
            assert {p.name for p in dist.iterdir()} == {"existing"}
            assert result.returncode != 0 and not marker.exists(), (label,result.stdout,result.stderr)
            assert not (target/"linux-package/nfpm.yaml").exists()
            return
        assert result.returncode == 0 and marker.is_file(), (label,result.stdout,result.stderr)
        record = json.loads(marker.read_text())
        arch = "x86_64" if host_arch == "x86_64" else "aarch64"
        output = dist / f"menrva-{version}-linux-{arch}.deb"
        assert record["args"][:6] == ["package","-f",str(target/"linux-package/nfpm.yaml"),
                                      "-p","deb","-t"]
        private = Path(record["args"][6])
        assert private.name == output.name and private.parent.parent == dist
        assert private.parent.name.startswith(".deb-") and not private.parent.exists()
        assert {p.name for p in dist.iterdir()} == {"existing", output.name}
        assert output.is_file()
        assert all(path.stat().st_mode & 0o7777 == 0o755
                   for path in (stage, *stage.rglob("*")) if path.is_dir())
        assert all(path.stat().st_mode & 0o7777 == 0o644
                   for path in (stage / "usr/share").rglob("*") if path.is_file())
        assert all((stage / name).stat().st_mode & 0o7777 == mode for name, mode in (
            ("usr/bin/menrva", 0o755), ("usr/bin/procraft", 0o755),
            ("usr/lib/procraft/libprocraft_web_view.so", 0o644)))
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
    for mask in (0o022, 0o027):
        attempt(f"umask-{mask:03o}", "ordinary", True, "x86_64", caller_umask=mask)
    attempt("newline", "bad\nname", True, "x86_64", valid=False)
    attempt("carriage", "bad\rname", False, "x86_64", valid=False)
    attempt("malformed-template", "ordinary", True, "x86_64", valid=False, malformed_template=True)
    print("Actual DEB shell invocation: eight literal-path/umask and three pre-nFPM refusal fixtures passed (real fixture DEBs).")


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
        for name in ("package.sh", "cargo-artifacts.py", "deb-package.py", "nfpm-config.py", "nfpm.yaml",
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
        for edge in (16,24,48,64,128,256,512):
            put(checkout/f"assets/app-icon/hicolor/{edge}x{edge}/apps/menrva.png", b"fixture")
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
""" + DEB_FIXTURE)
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
            assert (dist / f"menrva-{version}-linux-{arch}.deb").is_file()
            assert not list(dist.glob(".deb-*"))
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


def deb_output_fixtures(base):
    """Real dpkg-deb archive controls; no package installation or launch."""
    base.mkdir()
    producer = base / "nfpm"
    producer.write_text("#!/usr/bin/env python3\n" + DEB_FIXTURE)
    producer.chmod(0o755)
    previous = b"previous deliberately preserved Debian output"
    prior = {}
    template = (P / "nfpm.yaml").read_text()
    script = (P / "postinst.sh").read_bytes()

    def attempt(label, arch, version="1.2.3-beta.2", deb_version="1.2.3~beta.2-1",
                allowed=False, mutation="", existing="regular", source_mutation=""):
        case = base / f"{arch}-{label}"
        checkout = case / "source"
        source = checkout / "packaging/linux/postinst.sh"
        source.parent.mkdir(parents=True)
        source.write_bytes(script)
        stage = case / "stage"
        paths = {
            "usr/bin/menrva": 0o755, "usr/bin/procraft": 0o755,
            "usr/lib/procraft/libprocraft_web_view.so": 0o644,
            "usr/share/applications/procraft.desktop": 0o644,
            "usr/share/mime/packages/procraft.xml": 0o644,
            "usr/share/doc/procraft/LICENSE-MIT": 0o644,
            "usr/share/doc/procraft/LICENSE-APACHE": 0o644,
            "usr/share/doc/procraft/NOTICE": 0o644,
            "usr/share/doc/procraft/ATTRIBUTION.md": 0o644,
            "usr/share/doc/procraft/papirus/README.md": 0o644,
            "usr/share/extra words/fixture": 0o644,
        }
        paths.update({f"usr/share/icons/hicolor/{edge}x{edge}/apps/{name}.png": 0o644
                      for edge in (16,24,32,48,64,128,256,512) for name in ("menrva","procraft")})
        for name, mode in paths.items():
            p = stage / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(("synthetic staged file: " + (name.rsplit("/",1)[0] if name.endswith(".png") else name)).encode())
            p.chmod(mode)
        (stage / "usr/share/empty").mkdir()
        if source_mutation:
            path, replacement = {
                "missing-primary": ("usr/share/icons/hicolor/32x32/apps/menrva.png", None),
                "missing-compat": ("usr/share/icons/hicolor/256x256/apps/procraft.png", None),
                "mismatched-compat": ("usr/share/icons/hicolor/16x16/apps/procraft.png", b"different"),
                "empty-primary": ("usr/share/icons/hicolor/64x64/apps/menrva.png", b""),
                "missing-papirus": ("usr/share/doc/procraft/papirus/README.md", None),
            }[source_mutation]
            asset=stage/path
            if replacement is None: asset.unlink()
            else: asset.write_bytes(replacement)
        config_path = case / "nfpm.yaml"
        config_path.write_text(config.render(template, str(stage)))
        dist = case / "dist"
        dist.mkdir()
        output = dist / f"menrva-{version}-linux-{arch}.deb"
        foreign = case / "foreign"
        foreign.write_bytes(previous)
        previous_bytes = prior.get(arch, previous)
        if existing == "regular":
            output.write_bytes(previous_bytes)
        elif existing == "symlink":
            output.symlink_to(foreign)
        elif existing == "directory":
            output.mkdir()
        marker = case / "producer-receipt"
        env = {
            "PATH": str(base) + os.pathsep + os.defpath, "LANG": "C.UTF-8",
            "VERSION": version, "NFPM_ARCH": "amd64" if arch == "x86_64" else "arm64",
            "MOCK_DEB_VERSION": deb_version, "MOCK_DEB_MUTATION": mutation,
            "MOCK_DEB_PRODUCER": str(marker), "MOCK_DEB_PREVIOUS": str(foreign),
        }
        result = subprocess.run(
            ["python3", "-B", str(P / "deb-package.py"), "--root", str(checkout),
             "--stage", str(stage), "--config", str(config_path), "--output", str(output),
             "--version", version, "--arch", arch],
            env=env, capture_output=True, text=True, timeout=20,
        )
        assert (result.returncode == 0) == allowed, (label, result.stdout, result.stderr)
        assert not list(dist.glob(".deb-*")), label
        assert foreign.read_bytes() == previous
        if source_mutation:
            assert not marker.exists() and output.read_bytes()==previous_bytes, source_mutation
            return
        if existing in ("symlink", "directory"):
            assert not marker.exists()
            assert output.is_symlink() if existing == "symlink" else output.is_dir()
        else:
            produced = Path(marker.read_text())
            assert produced.name == output.name and produced.parent.parent == dist
            assert produced.parent.name.startswith(".deb-") and not produced.parent.exists()
        if allowed:
            assert output.is_file() and output.read_bytes() != previous_bytes
            assert subprocess.check_output(["dpkg-deb", "--field", str(output),
                                            "Version"], text=True).strip() == deb_version
            assert subprocess.check_output(["dpkg-deb", "--field", str(output),
                                            "Package"], text=True).strip() == "procraft"
            assert output.stat().st_mode & 0o777 == 0o644
            assert "Verified Debian package" in result.stdout
            if label == "stable":
                # Subsequent refusal cases preserve an actual valid prior DEB.
                prior[arch] = output.read_bytes()
        elif existing == "regular":
            assert output.read_bytes() == previous_bytes
            assert "Verified Debian package" not in result.stdout
            if mutation in ("private-directory", "writable-directory", "setgid-directory"):
                assert "wrong Debian directory mode: usr/share/empty" in result.stderr, result.stderr

    cases = 0
    for arch in ("x86_64", "aarch64"):
        for label, version, deb_version in (
            ("stable", "1.2.3", "1.2.3-1"),
            ("beta", "1.2.3-beta.2", "1.2.3~beta.2-1"),
            ("rc", "1.2.3-rc.98", "1.2.3~rc.98-1"),
            ("nightly", "1.2.3-nightly.20261225.1", "1.2.3~nightly.20261225.1-1"),
            ("nightly-beta", "1.2.3-beta.2-nightly.20261225.1", "1.2.3~beta.2-nightly.20261225.1-1"),
            ("nightly-fallback", "1.2.3-nightly.00010101.1", "1.2.3-nightly.00010101.1-1"),
            ("manual-coerced", "v1.02+dev", "1.2.0+dev-1"),
            ("manual-raw", "1.2~local", "1.2~local-1"),
        ):
            attempt(label, arch, version, deb_version, allowed=True)
            cases += 1
        for mutation in (
            "wrong-package", "wrong-version", "wrong-release", "wrong-epoch", "wrong-arch",
            "all-arch", "wrong-homepage", "missing-homepage", "duplicate-version",
            "wrong-app", "wrong-compat", "wrong-library", "wrong-desktop", "missing-mime",
            "extra-file", "extra-directory", "linked-compat", "wrong-app-mode", "wrong-share-mode",
            "private-directory", "writable-directory", "setgid-directory",
            "wrong-md5", "missing-md5", "wrong-postinst", "missing-postrm", "wrong-postmode",
            "extra-postscript", "stage-changed", "no-output", "bad-output", "directory-output",
            "symlink-output", "producer-fail", "producer-invalid-status",
        ):
            attempt(mutation, arch, mutation=mutation)
            cases += 1
        for source_mutation in ("missing-primary", "missing-compat", "mismatched-compat",
                                "empty-primary", "missing-papirus"):
            attempt(source_mutation, arch, source_mutation=source_mutation)
            cases += 1
        attempt("foreign-destination", arch, existing="symlink")
        attempt("directory-destination", arch, existing="directory")
        cases += 2
    print(f"Debian publication: {cases} actual dpkg-deb archive/producer controls; "
          "verified selected payload and previous output custody.")



def nix_checksum_fixtures(base):
    # Exercise the real updater against GNU sha256sum output for actual tiny
    # archives, and mutate only the manifest bytes. No archive download or
    # Nix invocation is needed for this receipt-selection gate.
    import hashlib
    import io
    import tarfile

    base.mkdir()
    version = "1.2.3-beta.2"
    tag = "v" + version
    repo = "vncvltvred/menrva"
    arches = ("x86_64", "aarch64")
    stems = ("procraft", "menrva")
    names = {
        stem: [f"{stem}-{version}-linux-{arch}.tar.gz" for arch in arches]
        for stem in stems
    }
    expected = {}
    for stem in stems:
        expected[stem] = {}
        for arch, name in zip(arches, names[stem]):
            path = base / name
            data = f"tiny archive receipt for {stem}, {arch}".encode()
            with tarfile.open(path, "w:gz") as archive:
                member = tarfile.TarInfo("fixture.txt")
                member.size = len(data)
                archive.addfile(member, io.BytesIO(data))
            expected[stem][arch] = hashlib.sha256(path.read_bytes()).hexdigest()

    def checksums(stem, mode):
        return subprocess.check_output(["sha256sum", mode, "--", *names[stem]], cwd=base)

    old = checksums("procraft", "--text")
    new = checksums("menrva", "--text")
    old_binary = checksums("procraft", "--binary")
    new_binary = checksums("menrva", "--binary")
    old_tagged = checksums("procraft", "--tag")
    new_tagged = checksums("menrva", "--tag")
    # Literal punctuation and a selected name inside an unrelated filename
    # are not that basename. Generate real GNU tagged rows for these too.
    selected = names["menrva"][0]
    unrelated = ("extra-" + selected, selected + ".sig", "*" + selected,
                 "(" + selected + ")", "prefix " + selected + " suffix",
                 "prefix \\ " + selected + " suffix", "prefix\n " + selected + " suffix",
                 "prefix\r " + selected + " suffix", "prefix) = " + selected + " (suffix")
    for name in unrelated:
        (base / name).write_bytes(b"unrelated checksum subject")
    unrelated_tagged = subprocess.check_output(["sha256sum", "--tag", "--", *unrelated], cwd=base)
    assert sum(row.startswith(b"\\SHA256 (") for row in unrelated_tagged.splitlines()) == 3
    source = base / "update.sh"
    shutil.copyfile(P.parent / "nix/update.sh", source)
    receipt = base / "release.json"
    receipt.write_bytes(b"existing release receipt")
    manifest = base / "checksums"
    marker = base / "curl-called"
    curl = base / "curl"
    curl.write_text(
        '#!/bin/sh\n'
        'printf "%s\\n" "$@" >"$CURL_MARKER"\n'
        '[ "$1" = -fsSL ] && [ "$2" = "$EXPECTED_URL" ] || exit 8\n'
        'cat "$CHECKSUM_FIXTURE"\n'
        'exit "$CURL_STATUS"\n'
    )
    curl.chmod(0o755)
    url = f"https://github.com/{repo}/releases/download/{tag}/SHA256SUMS.txt"
    env = {
        "PATH": str(base) + os.pathsep + os.defpath,
        "CHECKSUM_FIXTURE": str(manifest), "EXPECTED_URL": url,
        "CURL_MARKER": str(marker), "CURL_STATUS": "0",
    }

    def run(label, contents, chosen=None, curl_status="0"):
        manifest.write_bytes(contents)
        marker.unlink(missing_ok=True)
        before = receipt.stat()
        previous = receipt.read_bytes()
        result = subprocess.run(
            ["bash", str(source), tag], env=dict(env, CURL_STATUS=curl_status),
            capture_output=True, timeout=10,
        )
        assert marker.read_text().splitlines() == ["-fsSL", url], label
        assert not list(base.glob(".release.json.*")), label
        if chosen is None:
            after = receipt.stat()
            assert result.returncode != 0, (label, result.stdout, result.stderr)
            assert receipt.read_bytes() == previous, label
            assert (before.st_ino, before.st_mode, before.st_mtime_ns) == (
                after.st_ino, after.st_mode, after.st_mtime_ns), label
        else:
            assert result.returncode == 0, (label, result.stdout, result.stderr)
            assert json.loads(receipt.read_text()) == {
                "version": version, "assetStem": chosen, "repository": repo,
                "sha256": expected[chosen],
            }, label
            assert receipt.stat().st_mode & 0o777 == 0o644, label

    modern_x86 = names["menrva"][0].encode()
    old_x86 = names["procraft"][0].encode()
    digest = expected["menrva"]["x86_64"].encode()
    new_row = new.splitlines()[0] + b"\n"
    old_row = old.splitlines()[0] + b"\n"
    new_tagged_row = new_tagged.splitlines()[0] + b"\n"
    old_tagged_row = old_tagged.splitlines()[0] + b"\n"
    assert new_tagged_row.startswith(b"SHA256 (" + modern_x86 + b") = ")
    assert old_tagged_row.startswith(b"SHA256 (" + old_x86 + b") = ")
    positives = (
        ("legacy-text", old, "procraft"),
        ("legacy-binary", old_binary, "procraft"),
        ("modern-text", new, "menrva"),
        ("modern-binary", new_binary, "menrva"),
        ("mixed-modes", new_row + new_binary.splitlines()[1] + b"\n", "menrva"),
        ("crlf", new.replace(b"\n", b"\r\n"), "menrva"),
        ("unterminated-final-row", new.rstrip(b"\n"), "menrva"),
        ("prefer-modern", old + new, "menrva"),
        ("unused-legacy-malformed", new + old + old_x86 + b"\n", "menrva"),
        ("unused-legacy-duplicate", new + old + old_row, "menrva"),
        ("unused-legacy-tagged-pair", new + old_tagged, "menrva"),
        ("unused-legacy-tagged-duplicate", new + old + old_tagged_row, "menrva"),
        ("unrelated-tagged-names", old + unrelated_tagged, "procraft"),
        ("unclosed-unrelated-tagged-name",
         old + b"SHA256 (prefix " + modern_x86 + b" suffix\n", "procraft"),
        ("unclosed-escaped-unrelated-tagged-name",
         old + b"\\SHA256 (prefix\\\\ " + modern_x86 + b" suffix\n", "procraft"),
        ("unused-legacy-unclosed-tagged", new + b"SHA256 (" + old_x86 + b"\n", "menrva"),
        ("unrelated-stems", old + digest + b"  extra-" + modern_x86 + b"\n"
         + digest + b"  " + modern_x86 + b".sig\n"
         + b"unrelated malformed entry\n", "procraft"),
    )
    for label, contents, chosen in positives:
        run(label, contents, chosen)
    # These are complete GNU rows, not malformed selected basenames:
    # whitespace after the mode byte is part of a distinct real filename.
    # Generate both producer modes rather than manually labeling valid rows
    # with leading/trailing filename whitespace as malformed.
    distinct = (" " + selected, selected + " ", selected + " other")
    for name in distinct:
        (base / name).write_bytes(b"distinct literal filename")
    for mode in ("--text", "--binary"):
        literal_rows = subprocess.check_output(["sha256sum", mode, "--", *distinct], cwd=base)
        run("literal-whitespace-legacy-" + mode, old + literal_rows, "procraft")
        run("literal-whitespace-modern-" + mode, new + literal_rows, "menrva")
    # A recognizable selected basename in a noncanonical row must not
    # supply a digest, vanish into legacy selection, or evade duplicate
    # detection alongside a valid selected pair.
    malformed = {
        "bare-name": modern_x86 + b"\n",
        "bare-binary-name": b"*" + modern_x86 + b"\n",
        "extra-prefix": b"malformed extra " + modern_x86 + b"\n",
        "missing-digest": b"  " + modern_x86 + b"\n",
        "single-space": digest + b" " + modern_x86 + b"\n",
        "tab-delimiter": digest + b"\t" + modern_x86 + b"\n",
        "leading-space": b" " + new_row,
        "uppercase-digest": digest.upper() + b"  " + modern_x86 + b"\n",
        "short-digest": digest[:-1] + b"  " + modern_x86 + b"\n",
        "gnu-tagged": new_tagged_row,
        "gnu-tagged-missing-digest": b"SHA256 (" + modern_x86 + b") =\n",
        "gnu-tagged-missing-separator": b"SHA256 (" + modern_x86 + b")\n",
        "gnu-tagged-unclosed-exact-name": b"SHA256 (" + modern_x86 + b"\n",
        "gnu-tagged-unclosed-exact-name-no-eol": b"SHA256 (" + modern_x86,
        "gnu-tagged-escaped-unclosed-exact-name": b"\\SHA256 (" + modern_x86 + b"\n",
        "gnu-tagged-escaped-selected-name": b"\\" + new_tagged_row,
    }
    for label, row in malformed.items():
        run("no-legacy-fallback-" + label, old + row)
        run("no-malformed-duplicate-" + label, new + row)
    negatives = (
        ("single-modern-arch", old + new_row),
        ("duplicate-standard-row", new + new_row),
        ("legacy-malformed-duplicate", old + old_x86 + b"\n"),
        ("tagged-modern-pair-cannot-select-legacy", old + new_tagged),
        ("tagged-modern-pair-alone", new_tagged),
        ("tagged-legacy-pair-alone", old_tagged),
        ("tagged-legacy-duplicate", old + old_tagged_row),
        ("tagged-modern-second-architecture", old + new_tagged.splitlines()[1] + b"\n"),
        ("unclosed-tagged-modern-second-architecture",
         old + b"SHA256 (" + names["menrva"][1].encode() + b"\n"),
        ("unclosed-tagged-legacy-duplicate", old + b"SHA256 (" + old_x86 + b"\n"),
        ("modern-missing-arch", new_row),
        ("legacy-missing-arch", old_row),
        ("mixed-incomplete-pairs", old_row + new.splitlines()[1] + b"\n"),
        ("nul-in-digest", new[:12] + b"\0" + new[12:]),
        ("nul-in-name", new.replace(modern_x86, modern_x86[:5] + b"\0" + modern_x86[5:])),
        ("nul-in-unrelated-row", old + b"other\0 record\n"),
        ("empty-manifest", b""),
    )
    for label, contents in negatives:
        run(label, contents)
    run("partial-curl-failure", new, curl_status="7")
    # A genuine subsequent receipt update must still succeed after refusal.
    run("successful-retry", new_binary, "menrva")
    print(f"Nix checksum selection: {len(positives) + 4 + 2 * len(malformed) + len(negatives) + 2} "
          "actual updater cases; exact GNU rows, stem precedence and previous receipt custody.")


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
        deb_output_fixtures(t/"deb-output-fixtures")
        subprocess.run(["python3", "-B", str(P / "deb-removal-inventory-test.py")], check=True)
        nix_checksum_fixtures(t/"nix-checksum-fixtures")
        env=dict(os.environ, DIST=str(t/"dist"), CARGO_TARGET_DIR=str(t/"target"))
        for formats in ("", "   ", "rpm", "deb rpm", "deb deb", "tar\nappimage", "a*"):
            r=subprocess.run(["bash",str(P/"package.sh"),"--skip-build","--formats",formats], env=env, capture_output=True)
            assert r.returncode==2,(formats,r.returncode,r.stderr)
            assert not (t/"dist").exists() and not (t/"target").exists()
        for args in (["--formats"], ["--formats", "rpm", "--formats", "tar"],
                     ["--formats", "deb", "--formats", "tar"]):
            r = subprocess.run(["bash", str(P/"package.sh"), "--skip-build", *args], env=env, capture_output=True)
            assert r.returncode == 2 and b"--formats" in r.stderr, (args, r.returncode, r.stderr)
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
    print("Passed DEB/MSI product-link checks, four path cases, three unsafe paths, ten invalid selections, and ten isolated Nix custody cases.")

if __name__=="__main__": main()
