#!/usr/bin/env python3
import importlib.util
from pathlib import Path
p=Path(__file__).with_name("prepare.py")
spec=importlib.util.spec_from_file_location("prepare",p);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
r=m.recipe(Path("menrva-1.2.3-linux-x86_64.tar.gz"),"a"*64)
assert r["id"] == m.ID and r["command"] == "menrva"
assert r["runtime-version"] == "25.08"
assert r["modules"][0]["sources"][0]["sha256"] == "a"*64
assert "--device=dri" in r["finish-args"]
assert all(not a.startswith(("--filesystem=", "--socket=session-bus", "--socket=system-bus")) for a in r["finish-args"])
commands=r["modules"][0]["build-commands"]
assert sum(m.ID+".desktop" in x and x.startswith("install ") for x in commands) == 1
assert sum(m.ID+".png" in x for x in commands)==len(m.EDGES)
assert not any("libprocraft_web_view.so" in x for x in commands)
assert all(m.VERSION.fullmatch(v) for v in ("1.2.3","1.2.3-beta","1.2.3-rc.2"))
assert all(not m.VERSION.fullmatch(v) for v in ("v1.2.3","1.2.3;cmd","1.2.3-nightly.1","1.2.3\n"))
print("Flatpak exact manifest identity, bounded permission and ABI policy passed.")

# Drive actual prepare against admitted archive bytes, not only recipe generation.
import io, tarfile, tempfile, json
with tempfile.TemporaryDirectory() as td:
    t=Path(td)
    for arch, elf in (("x86_64",62),("aarch64",183)):
        root=f"menrva-1.2.3-linux-{arch}"
        archive=t/(root+".tar.gz")
        sums=t/"SHA256SUMS.txt"
        names=["bin/menrva","lib/procraft/libprocraft_web_view.so","share/applications/procraft.desktop","share/mime/packages/procraft.xml","share/doc/procraft/papirus/README.md"]
        names += [f"share/doc/procraft/{x}" for x in ("LICENSE-MIT","LICENSE-APACHE","NOTICE","ATTRIBUTION.md")]
        names += [f"share/icons/hicolor/{x}x{x}/apps/menrva.png" for x in m.EDGES]
        with tarfile.open(archive,"w:gz") as tar:
            for name in names:
                b=bytearray(64)
                if name.startswith(("bin/","lib/")):
                    b[:6]=b"\x7fELF\x02\x01";b[18:20]=elf.to_bytes(2,"little")
                info=tarfile.TarInfo(root+"/"+name);info.size=len(b);tar.addfile(info,io.BytesIO(b))
        sums.write_text(m.digest(archive)+"  "+archive.name+"\n")
        out=t/arch
        m.prepare("1.2.3",arch,archive,sums,out)
        assert (out/archive.name).read_bytes()==archive.read_bytes()
        assert json.loads((out/(m.ID+".json")).read_text())["modules"][0]["sources"][0]["sha256"] == m.digest(archive)
        assert (out/(m.ID+".metainfo.xml")).read_bytes()==m.render(False)
        try:m.prepare("1.2.3",arch,archive,sums,out)
        except ValueError:pass
        else:raise AssertionError("existing recipe replaced")
        sums.write_text("f"*64+"  "+archive.name+"\n")
        invalid=t/(arch+"-invalid")
        try:m.prepare("1.2.3",arch,archive,sums,invalid)
        except ValueError:pass
        else:raise AssertionError("bad checksum admitted")
        assert not invalid.exists()
print("Both architecture admissions, copied archive, metadata bytes and refusals passed.")


# Actual native workflow identity block with local tool stubs. No flatpak,
# OSTree, package installation, runtime or network is executed by this test.
import os
import subprocess

WORKFLOW = p.parents[3] / ".github/workflows/linux-flatpak.yml"
workflow = WORKFLOW.read_text()
marker = "      - name: Build and test private native bundle\n"
assert workflow.count(marker) == 1
start = workflow.index("        run: |\n", workflow.index(marker)) + len("        run: |\n")
lines = []
for line in workflow[start:].splitlines():
    if not line.strip():
        lines.append("")
    elif line.startswith("          "):
        lines.append(line[10:])
    else:
        break
block = "\n".join(lines) + "\n"

STUB = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
tool = Path(sys.argv[0]).name
args = sys.argv[1:]
arch = os.environ["ARCH"]
version = os.environ["MENRVA_FLATPAK_VERSION"]
fault = os.environ["FAULT"]
app = f"app/hex.vncvltvred.menrva/{arch}/master"
runtime = f"runtime/org.freedesktop.Platform/{arch}/25.08"
sdk = f"runtime/org.freedesktop.Sdk/{arch}/25.08"
platform_commit, sdk_commit, app_commit = "a"*64, "b"*64, "c"*64
bundle = f"artifacts/menrva-{version}-{arch}.flatpak"
with Path("calls.log").open("a") as log:
    log.write(json.dumps([tool, *args]) + "\\n")
if tool == "uname":
    assert args == ["-m"]
    print("aarch64" if fault == "wrong-host" and arch == "x86_64" else
          "x86_64" if fault == "wrong-host" else arch)
elif tool == "sudo":
    assert args in (["apt-get", "update"],
                    ["apt-get", "install", "-y", "--no-install-recommends",
                     "flatpak", "flatpak-builder", "appstream", "ostree"])
elif tool == "appstreamcli":
    assert args == ["validate", "--no-net", "recipe/hex.vncvltvred.menrva.metainfo.xml"]
    assert Path(args[-1]).is_file()
elif tool == "flatpak-builder":
    assert args == ["--user", "--arch=" + arch, "--default-branch=master", "--force-clean",
                    "--repo=local-repo", "build-dir", "recipe/hex.vncvltvred.menrva.json"]
    assert Path(args[-1]).is_file() and not Path("local-repo").exists()
    Path("local-repo").mkdir()
    Path("built").touch()
elif tool == "ostree":
    assert args == ["--repo=local-repo", "rev-parse", app] and Path("built").is_file()
    print("not-a-commit" if fault == "bad-export-commit" else app_commit)
    if fault == "failed-export-query":
        raise SystemExit(9)
elif tool == "flatpak":
    if args[:2] == ["--user", "remote-add"]:
        assert args == ["--user", "remote-add", "--if-not-exists", "flathub",
                        "https://flathub.org/repo/flathub.flatpakrepo"]
    elif args[:4] == ["--user", "install", "--noninteractive", "flathub"]:
        assert args[4:] == [runtime, sdk]
        Path("runtime-installed").touch()
    elif args[:5] == ["info", "--user", "--arch="+arch, "--show-ref", "--show-origin"]:
        assert args[5] == "--show-commit" and len(args) == 7 and args[6] in (runtime, sdk)
        assert Path("runtime-installed").is_file()
        ref = args[6]
        origin = "flathub"
        commit = platform_commit if ref == runtime else sdk_commit
        if ref == runtime:
            if fault == "wrong-runtime-ref":
                ref = ref.replace("/25.08", "/24.08")
            if fault == "wrong-runtime-origin":
                origin = "other"
            if fault == "bad-runtime-commit":
                commit = "bad"
            if fault == "runtime-drift-after-install" and Path("bundle-installed").is_file():
                commit = "d"*64
            if fault == "runtime-drift-after-test" and Path("dependency-tested").is_file():
                commit = "d"*64
        elif fault == "sdk-drift-after-build" and Path("built").is_file():
            commit = "d"*64
        print(ref, origin, commit)
        if fault == "runtime-query-failed":
            raise SystemExit(9)
        if fault == "runtime-query-duplicate":
            print(ref, origin, commit)
    elif args[:4] == ["info", "--user", "--arch="+arch, "--show-ref"]:
        assert args[4:] == ["--show-commit", "--show-runtime", "--show-sdk", app]
        assert Path("bundle-installed").is_file()
        ref, commit = app, app_commit
        runtime_value, sdk_value = runtime[len("runtime/"):], sdk[len("runtime/"):]
        if fault == "wrong-app-ref":
            ref = ref.replace("/master", "/other")
        if fault == "wrong-app-arch":
            ref = ref.replace("/"+arch+"/", "/wrong/")
        if fault == "wrong-app-commit" or (fault == "app-drift-after-test" and Path("dependency-tested").is_file()):
            commit = "d"*64
        if fault == "wrong-app-runtime":
            runtime_value = runtime_value.replace("/25.08", "/24.08")
        if fault == "wrong-app-sdk":
            sdk_value = sdk_value.replace("/"+arch+"/", "/wrong/")
        print(ref, commit, runtime_value, sdk_value)
        if fault == "failed-app-query":
            raise SystemExit(9)
    elif args[0] == "build-bundle":
        assert args == ["build-bundle", "--arch="+arch, "local-repo", bundle,
                        "hex.vncvltvred.menrva", "master"]
        if fault == "bundle-build-failed":
            raise SystemExit(9)
        Path(bundle).write_bytes(b"synthetic bundle; not executable")
    elif args[:4] == ["--user", "install", "--noninteractive", "--bundle"]:
        assert args[4:] == [bundle] and Path(bundle).is_file()
        if fault == "bundle-install-failed":
            raise SystemExit(9)
        Path("bundle-installed").touch()
    elif args[0] == "run":
        assert args[:5] == ["run", "--user", "--arch="+arch, "--commit="+app_commit,
                            "--runtime-commit="+platform_commit]
        assert Path("bundle-installed").is_file()
        if args[5] == app:
            assert args[6:] == ["--verify-release", version]
            Path("version-tested").touch()
            if fault == "version-failed":
                raise SystemExit(9)
        else:
            assert args[5:8] == ["--command=sh", app, "-c"] and len(args) == 9
            if "count=$((count+1))" in args[8]:
                lines = sys.stdin.read().splitlines()
                assert lines == Path("artifacts/expected-assets.sha256").read_text().splitlines()
                assert len(lines) == 14 and all(line.startswith("a"*64 + "  /app/share/") for line in lines)
                if fault == "installed-asset-mismatch": raise SystemExit(9)
                print("all mocked installed resource checks passed")
                Path("asset-tested").touch()
                raise SystemExit(0)
            assert args[8] == ("set -e; ldd /app/bin/menrva; "
                               "test -f /app/share/metainfo/hex.vncvltvred.menrva.metainfo.xml; "
                               "test -f /app/share/applications/hex.vncvltvred.menrva.desktop; "
                               "test ! -e /app/lib/menrva/libprocraft_web_view.so")
            assert Path("version-tested").is_file()
            Path("dependency-tested").touch()
            print("libfixture.so => not found" if fault == "dependency-missing" else "libfixture.so => /usr/lib/libfixture.so")
    elif args[:4] == ["info", "--user", "--arch="+arch, "--show-permissions"]:
        assert args[4:] == [app]
        print("[Context]\\nshared=network;ipc;")
    elif args == ["list", "--user", "--app", "--columns=ref"]:
        removed = Path("uninstalled").is_file()
        phase = "after" if removed else "before"
        # Other app IDs, branches and architectures are not the selected ref.
        print("other.app/" + arch + "/master")
        print(app[len("app/"):].replace("/master", "/other"))
        print(app[len("app/"):].replace("/" + arch + "/", "/other/"))
        if Path("bundle-installed").is_file() and fault != "missing-app-before":
            print(app[len("app/"):])
            if not removed and fault == "duplicate-app-before":
                print(app[len("app/"):])
        if fault == "list-failed-" + phase:
            raise SystemExit(9)
        if fault == "list-warning-" + phase:
            print("deployment could not be inspected", file=sys.stderr)
    elif args[:3] == ["--user", "uninstall", "--noninteractive"]:
        assert args[3:] == [app] and Path("dependency-tested").is_file() and Path("asset-tested").is_file()
        Path("uninstalled").touch()
        if fault == "bundle-replaced-after-test":
            Path(bundle).write_bytes(b"foreign replacement")
        if fault == "bundle-missing-after-test":
            Path(bundle).unlink()
        if fault == "bundle-identical-new-owner":
            former = Path(bundle).read_bytes()
            Path(bundle).rename(Path(bundle + ".old"))
            Path(bundle).write_bytes(former)
        if fault == "uninstall-failed":
            raise SystemExit(9)
        if fault != "uninstall-noop":
            Path("bundle-installed").unlink()
    else:
        raise AssertionError(args)
else:
    raise AssertionError(tool)
"""

def native_attempt(root, arch, fault, wanted):
    root.mkdir()
    (root / "artifacts").mkdir()
    (root / "artifacts/expected-assets.sha256").write_text("".join("a"*64 + f"  /app/share/fixture{i}\n" for i in range(14)))
    recipe = root / "recipe"
    recipe.mkdir()
    (recipe / (m.ID + ".json")).write_text(json.dumps(m.recipe(Path("fixture.tar.gz"), "a"*64)))
    (recipe / (m.ID + ".metainfo.xml")).write_bytes(m.render(False))
    bin_dir = root / "bin"
    bin_dir.mkdir()
    for name in ("sudo", "uname", "appstreamcli", "flatpak", "flatpak-builder", "ostree"):
        stub = bin_dir / name
        stub.write_text(STUB)
        stub.chmod(0o755)
    if fault == "stale-repository":
        (root / "local-repo").mkdir()
        (root / "local-repo/keep").write_bytes(b"prior repo")
    env = {"PATH": str(bin_dir) + os.pathsep + os.defpath, "HOME": str(root),
           "LC_ALL": "C", "ARCH": arch, "MENRVA_FLATPAK_VERSION": "1.2.3-beta.2",
           "FAULT": fault}
    result = subprocess.run(["bash", "-c", block], cwd=root, env=env,
                            capture_output=True, text=True, timeout=30)
    assert (result.returncode == 0) == wanted, (arch, fault, result.stdout, result.stderr)
    artifacts = root / "artifacts"
    if wanted:
        assert (root / "version-tested").is_file() and (root / "dependency-tested").is_file() and (root / "asset-tested").is_file()
        assert (root / "uninstalled").is_file() and not (root / "bundle-installed").exists()
        selected = f"{m.ID}/{arch}/master"
        assert (artifacts / "apps-before.txt").read_text().splitlines().count(selected) == 1
        assert selected not in (artifacts / "apps-after.txt").read_text().splitlines()
        assert (artifacts / "qualification.txt").is_file()
        assert (artifacts / "bundle-sha256.txt").is_file()
        assert (artifacts / "bundle-owner.txt").is_file()
        marker = "      - name: Recheck exact qualified bundle before upload"
        start = workflow.index("        run: |\n", workflow.index(marker))+len("        run: |\n")
        gate = "\n".join(line[10:] for line in workflow[start:workflow.index("      - uses: actions/upload-artifact", start)].splitlines() if line.startswith("          "))
        def upload_gate():
            return subprocess.run(["bash","-c",gate],cwd=root,env=env,capture_output=True,text=True).returncode
        assert upload_gate() == 0
        bundle_path = artifacts / f"menrva-1.2.3-beta.2-{arch}.flatpak"
        bundle_path.write_bytes(b"changed after qualification")
        assert upload_gate() != 0
        bundle_path.unlink()
        assert upload_gate() != 0
        assert (artifacts / "runtime-commit.txt").read_text() == "a"*64 + "\n"
        assert (artifacts / "sdk-commit.txt").read_text() == "b"*64 + "\n"
        assert (artifacts / "application-commit.txt").read_text() == "c"*64 + "\n"
        identity = (artifacts / "installed-identity.txt").read_text().splitlines()
        assert identity == [f"app/{m.ID}/{arch}/master " + "c"*64,
                            f"runtime/org.freedesktop.Platform/{arch}/25.08 " + "a"*64,
                            f"runtime/org.freedesktop.Sdk/{arch}/25.08 " + "b"*64]
    else:
        assert not (artifacts / "qualification.txt").exists(), fault
        assert not (artifacts / "installed-identity.txt").exists(), fault
        assert not (artifacts / "application-commit.txt").exists(), fault
        if fault not in {"version-failed", "dependency-missing", "installed-asset-mismatch", "runtime-drift-after-test",
                         "bundle-replaced-after-test", "bundle-missing-after-test", "bundle-identical-new-owner",
                         "app-drift-after-test", "uninstall-failed", "uninstall-noop", "missing-app-before",
                         "duplicate-app-before", "list-failed-before", "list-failed-after",
                         "list-warning-before", "list-warning-after"}:
            assert not (root / "version-tested").exists(), fault
        if fault in {"wrong-runtime-ref", "wrong-runtime-origin", "bad-runtime-commit",
                     "runtime-query-failed", "runtime-query-duplicate", "wrong-host",
                     "stale-repository"}:
            assert not (root / "built").exists()
        if fault == "stale-repository":
            assert (root / "local-repo/keep").read_bytes() == b"prior repo"


with tempfile.TemporaryDirectory(prefix="menrva-flatpak-deployment-") as td:
    root = Path(td)
    cases = 0
    for arch in ("x86_64", "aarch64"):
        native_attempt(root / (arch + "-valid"), arch, "none", True)
        cases += 1
        for fault in ("wrong-host", "stale-repository", "wrong-runtime-ref", "wrong-runtime-origin",
                      "bad-runtime-commit", "runtime-query-failed", "runtime-query-duplicate",
                      "sdk-drift-after-build", "runtime-drift-after-install", "bad-export-commit",
                      "failed-export-query", "bundle-build-failed", "bundle-install-failed",
                      "wrong-app-ref", "wrong-app-arch", "wrong-app-commit", "wrong-app-runtime",
                      "wrong-app-sdk", "failed-app-query", "version-failed", "dependency-missing", "installed-asset-mismatch",
                      "runtime-drift-after-test", "app-drift-after-test", "uninstall-failed",
                      "bundle-replaced-after-test", "bundle-missing-after-test", "bundle-identical-new-owner",
                      "uninstall-noop", "missing-app-before", "duplicate-app-before",
                      "list-failed-before", "list-failed-after", "list-warning-before", "list-warning-after"):
            native_attempt(root / (arch + "-" + fault), arch, fault, False)
            cases += 1
print(f"Flatpak deployment identity: {cases} actual workflow-block cases, exact refs, commits, "
      "runtime/SDK and test invocation (stub tools, no native installation).")
