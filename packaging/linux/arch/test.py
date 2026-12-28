#!/usr/bin/env python3
import hashlib, importlib.util, subprocess
import json
import os
from pathlib import Path
import shutil
import tempfile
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


# Model the documented pacman package-file report and invoke the actual
# pre-install gate from native-test.sh. No package manager or native builder
# runs here; the stub makepkg only produces deliberately selected receipts.
script = p.with_name("native-test.sh").read_text()
start = script.index('expected="$(python3 -B "$HERE/verify-output.py" expected ')
end = script.index('\npacman -U --noconfirm "$main"', start)
gate = script[start:end]
workflow = (p.parents[3] / ".github/workflows/linux-arch.yml").read_text()
assert "packaging/linux/arch/verify-output.py" in workflow
assert "/src/.menrva-workflow-admission/packaging/linux/arch/native-test.sh" in workflow


def executable(path, text):
    path.write_text(text)
    path.chmod(0o755)


def header(name, version, arch="x86_64"):
    return (f"Name            : {name}\nVersion         : {version}\n"
            "Description     : Menrva fixture\n"
            f"Architecture    : {arch}\nURL             : https://example.invalid\n")


def artifact(name, version, arch="x86_64", *, suffix=".zst", filename=None,
             report=None, status=0, kind="file"):
    return {"name": filename or f"{name}-{version}-{arch}.pkg.tar{suffix}",
            "report": header(name, version, arch) if report is None else report,
            "status": status, "kind": kind}


def pair(version, suffix=".zst"):
    return [artifact(name, version, suffix=suffix)
            for name in ("menrva-bin", "menrva-webview-bin")]


def attempt(base, version, files, *, allowed=False, preflight=False,
            recipe_edit=None, template_edit=None, after_build=None):
    selected = base / "selected tag/packaging/linux/arch"
    selected.mkdir(parents=True)
    for file in ("prepare.py", "PKGBUILD.in"):
        shutil.copyfile(p.with_name(file), selected / file)
    shutil.copyfile(p.parents[1] / "release_input.py",
                    selected.parent / "release_input.py")
    if template_edit:
        template = selected / "PKGBUILD.in"
        template.write_text(template_edit(template.read_text()))
    build = base / "build output"
    build.mkdir()
    archive = base / f"menrva-{version}-linux-x86_64.tar.gz"
    archive.write_bytes(b"stub archive for recipe admission")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    sums = base / "SHA256SUMS.txt"
    sums.write_text(f"{digest}  {archive.name}\n")
    shutil.copyfile(archive, build / archive.name)
    recipe = m.render(version, digest)
    if recipe_edit:
        recipe = recipe_edit(recipe)
    (build / "PKGBUILD").write_text(recipe)
    bin_dir = base / "bin"
    bin_dir.mkdir()
    executable(bin_dir / "useradd", """#!/bin/sh
[ "$#" = 2 ] && [ "$1" = -m ] && [ "$2" = builder ]
""")
    executable(bin_dir / "chown", """#!/bin/sh
[ "$#" = 3 ] && [ "$1" = -R ] && [ "$2" = builder:builder ] && [ "$3" = "$MOCK_BUILD" ]
""")
    executable(bin_dir / "vercmp", """#!/bin/sh
[ "$#" = 2 ] && [ "$1" = "$MOCK_PKGVER" ] && [ "$2" = "$MOCK_BASE" ] || exit 89
printf '%s\\n' -1
""")
    executable(bin_dir / "runuser", """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
build = Path(os.environ["MOCK_BUILD"])
assert sys.argv[1:] == ["-u", "builder", "--", "bash", "-c",
                       'cd "$1" && makepkg --nodeps --noconfirm --clean', "bash", str(build)]
Path(os.environ["MOCK_BUILT"]).write_text("builder called")
for item in json.loads(os.environ["MOCK_OUTPUTS"]):
    path = build / item["name"]
    if item["kind"] == "directory":
        path.mkdir()
    elif item["kind"] == "symlink":
        target = build / "local fixture"
        target.write_text("not a package")
        path.symlink_to(target)
    else:
        path.write_text(json.dumps(item))
if os.environ["MOCK_AFTER_BUILD"]:
    (build / "PKGBUILD").write_text(os.environ["MOCK_AFTER_BUILD"])
""")
    executable(bin_dir / "pacman", """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
assert sys.argv[1:5] == ["--color", "never", "-Qip", "--"], sys.argv
assert len(sys.argv) == 6 and os.environ["LC_ALL"] == "C"
path = Path(sys.argv[5])
with Path(os.environ["MOCK_QUERIED"]).open("a") as log:
    log.write(path.name + "\\n")
data = json.loads(path.read_text())
sys.stdout.write(data["report"])
raise SystemExit(data["status"])
""")
    env = {
        "PATH": str(bin_dir) + os.pathsep + os.defpath, "HOME": str(base),
        "LC_ALL": "C", "MOCK_HERE": str(p.parent), "MOCK_SOURCE": str(selected),
        "MOCK_BUILD": str(build), "MOCK_VERSION": version, "MOCK_PKGVER": m.pkgver(version),
        "MOCK_BASE": version.split("-")[0], "MOCK_ARCHIVE": str(archive), "MOCK_SUMS": str(sums),
        "MOCK_BUILT": str(base / "built"), "MOCK_QUERIED": str(base / "queried"),
        "MOCK_ACCEPTED": str(base / "accepted"), "MOCK_OUTPUTS": json.dumps(files),
        "MOCK_AFTER_BUILD": after_build or "",
    }
    runner = ('set -euo pipefail\nHERE="$MOCK_HERE"; source="$MOCK_SOURCE"; '
              'build="$MOCK_BUILD"; version="$MOCK_VERSION"; archive="$MOCK_ARCHIVE"; sums="$MOCK_SUMS"\n' + gate
              + '\nprintf "%s\\n" "$main" "$web" >"$MOCK_ACCEPTED"\n')
    result = subprocess.run(["bash", "-c", runner], cwd=base, env=env,
                            capture_output=True, text=True, timeout=15)
    assert (result.returncode == 0) == allowed, (base.name, result.stdout, result.stderr)
    if preflight:
        assert not (base / "built").exists(), base.name
        assert not (base / "queried").exists(), base.name
    else:
        assert (base / "built").read_text() == "builder called", base.name
    if allowed:
        accepted = (base / "accepted").read_text().splitlines()
        expected = [str(build / item["name"]) for item in files if not item["name"].endswith(".sig")]
        assert accepted == sorted(expected), (base.name, accepted, expected)
        assert len((base / "queried").read_text().splitlines()) == 2
    else:
        assert not (base / "accepted").exists(), base.name
    # Header checks must never modify native outputs.
    for item in files if not preflight else []:
        path = build / item["name"]
        if item["kind"] == "file":
            assert json.loads(path.read_text()) == item, (base.name, path)


with tempfile.TemporaryDirectory(prefix="menrva-arch-output-") as td:
    root = Path(td)
    cases = 0
    def control(label, version, files, **kwargs):
        attempt(root / label, version, files, **kwargs)

    for version, suffix in (("1.2.3", ".zst"), ("1.2.3-beta.2", ".xz"),
                            ("1.2.3-rc.1", ""), ("1.2.3-alpha.2", ".gz")):
        full = m.pkgver(version) + "-1"
        files = pair(full, suffix)
        # A detached signature remains a companion, not a third package.
        files += [artifact("ignored", full, filename=files[0]["name"] + ".sig")]
        control("good-" + version, version, files, allowed=True)
        cases += 1
    version = "1.2.3-beta.2"
    expected = m.pkgver(version) + "-1"
    first, second = pair(expected)
    good = [first, second]
    for label, files in {
        "wrong-pkgver": [first, artifact("menrva-webview-bin", "1.2.2-1")],
        "wrong-pkgrel": pair(m.pkgver(version) + "-2"),
        "header-filename-disagree": [first, artifact("menrva-webview-bin", "1.2.2-1",
                                                    filename=second["name"])],
        "wrong-arch": [first, artifact("menrva-webview-bin", expected, "aarch64")],
        "any-arch": [first, artifact("menrva-webview-bin", expected, "any")],
        "wrong-basename": [first, dict(second, name="other.pkg.tar.zst")],
        "wrong-basename-release": [first, dict(second, name=second["name"].replace("-1-", "-2-"))],
        "unsupported-suffix": [first, dict(second, name=second["name"].replace(".zst", ".other"))],
        "foreign-name": [first, artifact("other", expected)],
        "duplicate-role": [first, artifact("menrva-bin", expected, suffix=".gz")],
        "missing-package": [first],
        "extra-package": good + [artifact("other", expected)],
        "query-failed": [first, dict(second, status=1)],
        "query-empty": [first, dict(second, report="")],
        "query-missing-architecture": [first, dict(second, report="Name : menrva-webview-bin\nVersion : " + expected + "\n")],
        "query-duplicate": [first, dict(second, report=second["report"] + "Architecture : x86_64\n")],
        "query-malformed": [first, dict(second, report=second["report"] + "Architecture malformed\n")],
        "query-wrapped-value": [first, dict(second, report=second["report"].replace("x86_64", "x86_64 other"))],
        "directory": [first, dict(second, kind="directory")],
        "symlink": [first, dict(second, kind="symlink")],
    }.items():
        control(label, version, files)
        cases += 1
    for label, recipe_edit, template_edit in (
        ("wrong-generated-version", lambda s: s.replace("pkgver=" + m.pkgver(version), "pkgver=1.2.2"), None),
        ("wrong-generated-release", lambda s: s.replace("pkgrel=1", "pkgrel=2"), None),
        ("wrong-generated-arch", lambda s: s.replace("arch=('x86_64')", "arch=('any')"), None),
        ("duplicate-generated-version", lambda s: s + "\npkgver=1.2.2\n", None),
        ("epoch", lambda s: s + "\nepoch=1\n", None),
        ("wrong-selected-names", None, lambda s: s.replace("pkgname=('menrva-bin' 'menrva-webview-bin')", "pkgname=('other')")),
        ("skipped-checksum", lambda s: s.replace(next(line for line in s.splitlines() if line.startswith("sha256sums=")), "sha256sums=('SKIP')"), None),
        ("substituted-checksum", lambda s: s.replace(next(line for line in s.splitlines() if line.startswith("sha256sums=")), "sha256sums=('" + "b"*64 + "')"), None),
        ("wrong-source-arch", lambda s: s.replace("linux-x86_64.tar.gz", "linux-aarch64.tar.gz"), None),
        ("duplicate-checksum", lambda s: s + "\nsha256sums=('SKIP')\n", None),
        ("changed-command", lambda s: s.replace("install -Dm755 bin/menrva", "install -Dm644 bin/menrva"), None),
    ):
        control(label, version, good, preflight=True,
                recipe_edit=recipe_edit, template_edit=template_edit)
        cases += 1
    # A later same-source recipe release number is admitted only if both the
    # selected template and its generated recipe declare the same value.
    release2 = lambda s: s.replace("pkgrel=1", "pkgrel=2.1")
    control("selected-release-2.1", version, pair(m.pkgver(version) + "-2.1"),
            allowed=True, recipe_edit=release2, template_edit=release2)
    cases += 1
    # A producer rewriting the recipe after expected_version was captured
    # cannot authorize the changed package version.
    mutated = m.render(version, "a" * 64).replace("pkgrel=1", "pkgrel=9")
    control("recipe-changed-after-capture", version, pair(m.pkgver(version) + "-9"),
            after_build=mutated)
    cases += 1
    control("recipe-changed-after-capture-correct-version", version, good,
            after_build=mutated)
    cases += 1
print(f"Arch output admission: {cases} actual pre-install gate cases (stub makepkg/pacman), "
      "exact selected names, version/release, architecture and filename.")
