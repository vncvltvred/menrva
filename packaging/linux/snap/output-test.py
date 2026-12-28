#!/usr/bin/env python3
"""Offline qualification of the actual Snap build/install workflow block."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
VERSION = "1.2.3-beta.2"
SOURCE = b"original packed Snap fixture bytes"
FOREIGN = b"other same-version Snap fixture bytes"

workflow = (ROOT / ".github/workflows/linux-snap.yml").read_text()
native = workflow.split("      - name: Build strict private Snap and verify actual local install\n", 1)[1]
native = native.split("        run: |\n", 1)[1].split("      - uses:", 1)[0]
block = "\n".join(line[10:] for line in native.splitlines()) + "\n"

DRIVER = """#!/usr/bin/python3
import hashlib
import json
import os
from pathlib import Path
import sys

root = Path(os.environ["MOCK_ROOT"])
arch = os.environ["ARCH"]
version = os.environ["MENRVA_SNAP_VERSION"]
bundle = root / "artifacts" / f"menrva-{version}-{arch}.snap"
settings = json.loads((root / "settings.json").read_text())
state = root / "state.json"
installed = root / "installed.snap"
tool = Path(sys.argv[0]).name
args = sys.argv[1:]
with (root / "calls.jsonl").open("a") as log:
    log.write(json.dumps([tool, *args]) + "\\n")
if tool == "sudo":
    tool, args = args[0], args[1:]
if tool == "uname":
    assert args == ["-m"]
    print(settings.get("host", arch))
elif tool == "apt-get":
    assert args in (["update"], ["install", "-y", "--no-install-recommends", "squashfs-tools", "python3-yaml"])
elif tool == "curl":
    assert args == ["--fail", "--silent", "--show-error", "--max-time", "30", "--noproxy", "*",
                    "--unix-socket", "/run/snapd.socket",
                    "http://localhost/v2/snaps?select=all&snaps=menrva"], args
    count = len([line for line in (root / "calls.jsonl").read_text().splitlines()
                 if json.loads(line)[0] == "curl"])
    response = {"type": "sync", "status-code": 200, "result": json.loads(state.read_text())}
    if count == 1 and "initial_response" in settings:
        print(settings["initial_response"])
    else:
        print(json.dumps(response))
    if count == settings.get("fail_query"):
        sys.exit(7)
elif tool == "snapcraft":
    if args == ["version"]:
        print("snapcraft version fixture")
    else:
        assert args == ["pack", "--destructive-mode", "--output", str(bundle)], args
        assert Path.cwd() == root / "recipe"
        if settings.get("pack_symlink"):
            bundle.symlink_to(root / "foreign.snap")
        else:
            bundle.write_bytes(bytes.fromhex(settings["source"]))
        if "after_pack" in settings:
            state.write_text(json.dumps(settings["after_pack"]))
        if settings.get("pack_fail"):
            sys.exit(5)
elif tool == "unsquashfs":
    assert args == ["-cat", str(bundle), "meta/snap.yaml"], args
    print(settings["metadata"], end="")
    if settings.get("metadata_fail"):
        sys.exit(5)
elif tool == "sha256sum":
    assert len(args) == 2 and args[0] == "--"
    revision = json.loads(state.read_text())[0]["revision"]
    assert args[1] == f"/var/lib/snapd/snaps/menrva_{revision}.snap", args
    print(hashlib.sha256(installed.read_bytes()).hexdigest() + "  " + args[1])
    if settings.get("sha_fail"):
        sys.exit(5)
elif tool == "snap":
    if args == ["install", "snapcraft", "--classic"] or args == ["version"]:
        print("snap tool fixture")
    elif args and args[0] == "install":
        assert args == ["install", "--dangerous", str(bundle)], args
        state.write_text(json.dumps(settings["installed"]))
        installed.write_bytes(bytes.fromhex(settings.get("installed_bytes", settings["source"])))
        if settings.get("install_fail"):
            sys.exit(5)
    elif args in (["list", "menrva"], ["connections", "menrva"]):
        print("installed package / connection receipt fixture")
        if settings.get("list_fail") and args[0] == "list":
            sys.exit(5)
    elif args and args[0] == "run":
        assert args == ["run", "menrva", "--verify-release", version], args
        if "after_run" in settings:
            state.write_text(json.dumps(settings["after_run"]))
        if settings.get("after_run_bytes"):
            installed.write_bytes(bytes.fromhex(settings["after_run_bytes"]))
        if settings.get("after_run_bundle"):
            bundle.write_bytes(bytes.fromhex(settings["after_run_bundle"]))
        if settings.get("run_fail"):
            sys.exit(5)
    elif args == ["remove", "--purge", "menrva"]:
        # The stub itself refuses to erase an unowned revision or bytes.
        assert json.loads(state.read_text()) == settings["expected"], state.read_text()
        assert installed.read_bytes() == bytes.fromhex(settings["source"])
        if settings.get("remove_fail"):
            sys.exit(5)
        if not settings.get("remove_ignored"):
            state.write_text("[]")
            installed.unlink()
    else:
        raise AssertionError(args)
else:
    raise AssertionError([tool, *args])
"""


def package_metadata(arch):
    translated = {"x86_64": "amd64", "aarch64": "arm64"}[arch]
    # Normal Snapcraft-built metadata (not its source recipe), including
    # legitimate extra metadata and multiline text.
    return (
        f"name: menrva\nversion: {VERSION}\narchitectures:\n- {translated}\n"
        "base: core24\nconfinement: strict\ngrade: devel\n"
        "summary: Menrva\n"
        "description: |\n  Painting studio with ordinary multiline metadata.\n"
        "apps:\n  menrva:\n    command: bin/menrva\n"
        "    plugs: [desktop, wayland, home]\n"
        "    environment:\n      MENRVA_WINDOW_FLAVOUR: snap\n"
        "environment:\n  LD_LIBRARY_PATH: $SNAP/usr/lib\n"
    )


def installation(revision="x1", **changes):
    data = {
        "name": "menrva", "version": VERSION, "status": "active", "type": "app",
        "confinement": "strict", "revision": revision, "id": "",
        "mounted-from": f"/var/lib/snapd/snaps/menrva_{revision}.snap",
        "apps": [{"name": "menrva"}],
    }
    data.update(changes)
    return [data]


def attempt(root, arch, label, *, allowed=False, expect_pack=True,
            expect_install=True, expect_run=True, expect_remove=True, **changes):
    base = root / f"{arch}-{label}"
    base.mkdir()
    (base / "artifacts").mkdir()
    (base / "recipe").mkdir()
    (base / "bin").mkdir()
    verifier = base / ".menrva-workflow-admission/packaging/linux/snap/verify-output.py"
    verifier.parent.mkdir(parents=True)
    verifier.symlink_to(HERE / "verify-output.py")
    driver = base / "bin/driver"
    driver.write_text(DRIVER)
    driver.chmod(0o755)
    for command in ("uname", "sudo", "curl", "snap", "snapcraft", "unsquashfs"):
        (driver.parent / command).symlink_to(driver.name)
    settings = {
        "source": SOURCE.hex(), "metadata": package_metadata(arch),
        "installed": installation(), "expected": installation(),
    }
    settings.update(changes)
    state = base / "state.json"
    state.write_text(json.dumps(settings.get("before", [])))
    (base / "settings.json").write_text(json.dumps(settings))
    foreign = base / "foreign.snap"
    foreign.write_bytes(FOREIGN)
    bundle = base / "artifacts" / f"menrva-{VERSION}-{arch}.snap"
    if settings.get("existing_bundle") == "file":
        bundle.write_bytes(FOREIGN)
    elif settings.get("existing_bundle") == "link":
        bundle.symlink_to(foreign)
    env = {
        "PATH": str(driver.parent) + os.pathsep + os.defpath,
        "HOME": str(base), "LC_ALL": "C", "MOCK_ROOT": str(base),
        "GITHUB_WORKSPACE": str(base), "ARCH": arch, "MENRVA_SNAP_VERSION": VERSION,
    }
    result = subprocess.run(["bash", "-c", block], cwd=base, env=env,
                            capture_output=True, text=True, timeout=15)
    assert (result.returncode == 0) == allowed, (label, arch, result.stdout, result.stderr)
    calls = [json.loads(line) for line in (base / "calls.jsonl").read_text().splitlines()]
    assert any(c[:2] == ["snapcraft", "pack"] for c in calls) == expect_pack, label
    assert any(c[:4] == ["sudo", "snap", "install", "--dangerous"] for c in calls) == expect_install, label
    assert any(c[:2] == ["snap", "run"] for c in calls) == expect_run, label
    assert sum(c == ["sudo", "snap", "remove", "--purge", "menrva"] for c in calls) == expect_remove, label
    receipts = ("qualification.txt", "installed-revision.txt", "snap-sha256.txt")
    assert all((base / "artifacts" / name).exists() == allowed for name in receipts), label
    if allowed:
        assert (base / "artifacts/installed-revision.txt").read_text() == "x1\n"
        assert (base / "artifacts/snap-sha256.txt").read_text() == hashlib.sha256(SOURCE).hexdigest() + "\n"
        assert json.loads(state.read_text()) == []
        assert bundle.read_bytes() == SOURCE
    if settings.get("before"):
        assert json.loads(state.read_text()) == settings["before"]
    if settings.get("existing_bundle"):
        assert bundle.read_bytes() == FOREIGN
    assert foreign.read_bytes() == FOREIGN


with tempfile.TemporaryDirectory(prefix="menrva-snap-output-") as td:
    root = Path(td)
    cases = 0
    for arch in ("x86_64", "aarch64"):
        def run(label, **kwargs):
            attempt(root, arch, label, **kwargs)

        run("good", allowed=True)
        explicit = installation(devmode=False, jailmode=False, trymode=False, broken="")
        run("good-explicit-flags", allowed=True, installed=explicit, expected=explicit)
        cases += 2
        before_pack = {
            "wrong-host": {"host": "other"},
            "existing-active": {"before": installation("9")},
            "existing-disabled": {"before": installation("9", status="installed")},
            "query-fails-valid-output": {"fail_query": 1},
            "query-malformed": {"initial_response": "{"},
            "query-duplicate": {"initial_response": '{"type":"sync","status-code":200,"result":[{}],"result":[]}'},
            "query-async": {"initial_response": '{"type":"async","status-code":200,"result":[]}'},
            "query-not-array": {"initial_response": '{"type":"sync","status-code":200,"result":{}}'},
            "existing-output": {"existing_bundle": "file"},
            "existing-output-link": {"existing_bundle": "link"},
        }
        for label, settings in before_pack.items():
            run(label, expect_pack=False, expect_install=False, expect_run=False,
                expect_remove=False, **settings)
            cases += 1
        metadata = package_metadata(arch)
        other_arch = "arm64" if arch == "x86_64" else "amd64"
        native_arch = "amd64" if arch == "x86_64" else "arm64"
        for label, settings in {
            "pack-failed": {"pack_fail": True},
            "pack-link": {"pack_symlink": True},
            "pack-empty": {"source": ""},
            "metadata-fail": {"metadata_fail": True},
            "foreign-name": {"metadata": metadata.replace("name: menrva", "name: foreign")},
            "wrong-version": {"metadata": metadata.replace(VERSION, "1.2.2")},
            "wrong-arch": {"metadata": metadata.replace("- " + native_arch, "- " + other_arch)},
            "arch-independent": {"metadata": metadata.replace("- " + native_arch, "- all")},
            "wrong-base": {"metadata": metadata.replace("core24", "core22")},
            "wrong-confinement": {"metadata": metadata.replace("strict", "classic")},
            "wrong-grade": {"metadata": metadata.replace("devel", "stable")},
            "wrong-type": {"metadata": metadata + "type: base\n"},
            "wrong-command": {"metadata": metadata.replace("bin/menrva", "bin/foreign")},
            "duplicate-version": {"metadata": metadata + "version: " + VERSION + "\n"},
            "duplicate-app": {"metadata": metadata.replace("    command: bin/menrva",
                                                            "    command: bin/foreign\n    command: bin/menrva")},
            "extra-app": {"metadata": metadata.replace("\nenvironment:\n", "\n  foreign: {command: bin/other}\nenvironment:\n", 1)},
            "wrong-window-flavour": {"metadata": metadata.replace("MENRVA_WINDOW_FLAVOUR: snap", "MENRVA_WINDOW_FLAVOUR: modern")},
            "missing-window-flavour": {"metadata": metadata.replace("    environment:\n      MENRVA_WINDOW_FLAVOUR: snap\n", "")},
            "empty-window-overrides-global": {"metadata": metadata.replace("MENRVA_WINDOW_FLAVOUR: snap", 'MENRVA_WINDOW_FLAVOUR: ""').replace("\nenvironment:\n", "\nenvironment:\n  MENRVA_WINDOW_FLAVOUR: snap\n", 1)},
            "wrong-window-overrides-global": {"metadata": metadata.replace("MENRVA_WINDOW_FLAVOUR: snap", "MENRVA_WINDOW_FLAVOUR: modern").replace("\nenvironment:\n", "\nenvironment:\n  MENRVA_WINDOW_FLAVOUR: snap\n", 1)},
            "malformed-app-environment": {"metadata": metadata.replace("    environment:\n      MENRVA_WINDOW_FLAVOUR: snap", "    environment: false")},
            "malformed-global-environment": {"metadata": metadata.replace("environment:\n  LD_LIBRARY_PATH: $SNAP/usr/lib", "environment: false")},
            "malformed-yaml": {"metadata": metadata + "bad: [\n"},
            "multiple-documents": {"metadata": metadata + "---\n{}\n"},
            "appeared-during-pack": {"after_pack": installation("9")},
            "second-query-failed": {"fail_query": 2},
        }.items():
            run(label, expect_install=False, expect_run=False, expect_remove=False, **settings)
            cases += 1
        for label, settings in {
            "install-fail": {"install_fail": True},
            "installed-empty": {"installed": []},
            "installed-duplicate": {"installed": installation() + installation("x2")},
            "installed-version": {"installed": installation(version="1.2.2")},
            "installed-inactive": {"installed": installation(status="installed")},
            "installed-name": {"installed": installation(name="foreign")},
            "installed-store": {"installed": installation("9")},
            "installed-store-id": {"installed": installation(id="store-id")},
            "installed-dev": {"installed": installation(devmode=True)},
            "installed-try": {"installed": installation(trymode=True)},
            "installed-jail": {"installed": installation(jailmode=True)},
            "installed-classic": {"installed": installation(confinement="classic")},
            "installed-broken": {"installed": installation(broken="bad")},
            "installed-app": {"installed": installation(apps=[{"name": "foreign"}])},
            "installed-mount": {"installed": installation(**{"mounted-from": "/other.snap"})},
            "installed-foreign-bytes": {"installed_bytes": FOREIGN.hex()},
            "installed-sha-fail": {"sha_fail": True},
            "installed-query-fail": {"fail_query": 3},
        }.items():
            run(label, expect_run=False, expect_remove=False, **settings)
            cases += 1
        for label, settings in {
            "run-failed": {"run_fail": True},
            "list-failed": {"list_fail": True, "expect_run": False},
            "artifact-changed": {"after_run_bundle": FOREIGN.hex()},
            "remove-failed": {"remove_fail": True},
            "remove-ignored": {"remove_ignored": True},
        }.items():
            run(label, **settings)
            cases += 1
        for label, settings in {
            "changed-active": {"after_run": installation("x2")},
            "changed-active-bytes": {"after_run_bytes": FOREIGN.hex()},
        }.items():
            run(label, expect_remove=False, **settings)
            cases += 1
print(f"Snap output identity: {cases} actual workflow gate cases across both architectures; "
      "only the exact local packed revision can qualify or be purged.")

# An effective window flavour may be inherited from the Snap environment, or an
# application-specific value may override a different global default.
for arch in ("x86_64", "aarch64"):
    metadata = package_metadata(arch)
    global_only = metadata.replace(
        "    environment:\n      MENRVA_WINDOW_FLAVOUR: snap\n", ""
    ).replace("\nenvironment:\n", "\nenvironment:\n  MENRVA_WINDOW_FLAVOUR: snap\n", 1)
    local_override = metadata.replace(
        "\nenvironment:\n", "\nenvironment:\n  MENRVA_WINDOW_FLAVOUR: modern\n", 1)
    for data in (global_only, local_override):
        subprocess.run(["python3", str(HERE / "verify-output.py"), "packed", VERSION, arch],
                       input=data, text=True, check=True)
print("Snap effective window identity: four direct positive inheritance/override controls passed.")
