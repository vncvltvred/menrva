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
assert "            packaging/linux/installed-assets.py\n" in workflow
# The exact current workflow verifies the main package before optional install,
# then both package owners before the installed inventory/removal step.
main_checks = [i for i,line in enumerate(script.splitlines()) if "--format arch-main --verify-installed-root /" in line]
web_checks = [i for i,line in enumerate(script.splitlines()) if "--format arch-webview --verify-installed-root /" in line]
lines = script.splitlines()
assert len(main_checks)==2 and len(web_checks)==1
assert lines.index('pacman -U --noconfirm "$main"') < main_checks[0] < lines.index('pacman -U --noconfirm "$web"') < web_checks[0] < main_checks[1] < lines.index("pacman -Qk menrva-bin menrva-webview-bin")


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

# Run the actual post-install ownership and removal shell gate within an
# isolated fixture namespace. Fake pacman handles only its explicit commands.
removal_gate = script[script.index("pacman -Qk menrva-bin menrva-webview-bin"):script.index('\nreview_pair\nfor name in')]
with tempfile.TemporaryDirectory(prefix="menrva-arch-removal-") as td:
    root = Path(td)
    count = 0
    for mode in ("clean", "legacy-preserved", "exec-file", "library-link", "desktop-file", "icon-link",
                 "database-main", "database-web", "database-failed", "database-empty", "database-missing-pacman", "query-failed", "query-missing",
                 "query-relative", "remove-failed"):
        work = root / mode
        work.mkdir()
        bin_dir = work / "mock"; bin_dir.mkdir()
        owned = [work / "usr/bin/menrva", work / "usr/lib/menrva/libprocraft_web_view.so",
                 work / "usr/share/applications/hex.vncvltvred.menrva.desktop",
                 work / "usr/share/icons/hicolor/48x48/apps/menrva.png"]
        for f in owned:
            f.parent.mkdir(parents=True, exist_ok=True); f.write_bytes(b"fixture")
        foreign = work / "usr/bin/procraft"
        foreign.write_bytes(b"foreign")
        env = dict(os.environ, PATH=str(bin_dir) + ":" + os.environ["PATH"], MOCK_MODE=mode,
                   MOCK_OWNED=json.dumps([str(f) for f in owned]), MOCK_MARKER=str(work / "removed"))
        executable(bin_dir / "pacman", """#!/usr/bin/env python3
import sys,os,json
from pathlib import Path
args=sys.argv[1:]
mode=os.environ['MOCK_MODE']
owned=[Path(p) for p in json.loads(os.environ['MOCK_OWNED'])]
marker=Path(os.environ['MOCK_MARKER'])
if args==['-Qk','menrva-bin','menrva-webview-bin']: sys.exit(0)
if args==['-Qlq','menrva-bin','menrva-webview-bin']:
    if mode=='query-failed': sys.exit(1)
    if mode=='query-missing': owned=owned[1:]
    for p in owned: print(str(p.parent)+'/'); print(p)
    if mode=='query-relative': print('relative')
    sys.exit(0)
if args==['-R','--noconfirm','menrva-webview-bin','menrva-bin']:
    if mode=='remove-failed': sys.exit(1)
    marker.touch()
    for p in owned: p.unlink()
    if mode=='exec-file': owned[0].write_bytes(b'remaining')
    if mode=='library-link': owned[1].symlink_to('absent')
    if mode=='desktop-file': owned[2].write_bytes(b'remaining')
    if mode=='icon-link': owned[3].symlink_to('absent')
    sys.exit(0)
if args==['-Qq']:
    if mode=='database-failed': sys.exit(1)
    if mode=='database-empty': sys.exit(0)
    if mode!='database-missing-pacman': print('pacman')
    print('foreign')
    if mode=='database-main': print('menrva-bin')
    if mode=='database-web': print('menrva-webview-bin')
    sys.exit(0)
sys.exit(97)
""")
        gate = removal_gate.replace("/usr/bin/menrva", str(owned[0])).replace(
            "/usr/lib/menrva/libprocraft_web_view.so", str(owned[1]))
        result = subprocess.run(["bash", "-euo", "pipefail", "-c", gate], env=env,
                                capture_output=True, text=True)
        assert (result.returncode == 0) == (mode in {"clean", "legacy-preserved"}), (mode, result.stderr)
        assert foreign.read_bytes() == b"foreign"
        if mode in {"query-failed", "query-relative", "query-missing"}:
            assert not (work / "removed").exists(), mode
        count += 1
print(f"Arch installed ownership and removal: {count} actual post-install gate controls (stub pacman).")

# Run the exact post-main-install optional-package gate independently; a
# missing main package or unusable database is not evidence of optional absence.
optional_start = script.index('installed="$(pacman -Qq)"')
optional_end = script.index('\nmenrva --verify-release', optional_start)
optional_gate = script[optional_start:optional_end]
with tempfile.TemporaryDirectory(prefix="menrva-arch-optional-db-") as td:
    mock = Path(td) / "pacman"
    executable(mock, """#!/bin/bash
[ "$*" = "-Qq" ] || exit 97
case "$MOCK_CASE" in
  good) printf 'pacman\nmenrva-bin\nbase\n' ;;
  empty) : ;;
  missing-pacman) printf 'menrva-bin\nbase\n' ;;
  missing-main) printf 'pacman\nbase\n' ;;
  optional-present) printf 'pacman\nmenrva-bin\nmenrva-webview-bin\n' ;;
  failed-query) exit 1 ;;
esac
""")
    for mode in ("good", "empty", "missing-pacman", "missing-main", "optional-present", "failed-query"):
        result = subprocess.run(["bash", "-euo", "pipefail", "-c", optional_gate],
                                env=dict(os.environ, PATH=td + ":" + os.environ["PATH"], MOCK_CASE=mode),
                                capture_output=True, text=True)
        assert (result.returncode == 0) == (mode == "good"), (mode, result.stderr)
print("Arch optional installation database: six actual gate controls (stub pacman).")

# Exercise the actual post-removal publication gate using independently
# inspected package bytes; no package manager or install runs here.
publication = script[script.index("\nreview_pair\nfor name in"):].strip()
with tempfile.TemporaryDirectory(prefix="menrva-arch-receipt-") as td:
    base=Path(td)
    for mode in ("exact","changed-main","changed-web","replaced-same-bytes","symlink-source",
                 "missing-source","changed-copy","symlink-copy","occupied-output","late-identical-output","late-foreign-output"):
        case=base/mode;case.mkdir()
        out=case/"out";out.mkdir()
        main=case/"main.pkg.tar.zst";web=case/"web.pkg.tar.zst"
        main.write_bytes(b"main package");web.write_bytes(b"web package")
        receipt=subprocess.check_output(["python3","-B",str(p.with_name("verify-output.py")),"receipt",str(main),str(web)],text=True).splitlines()
        for item, owner in zip((main,web),receipt):
            assert owner.split(":")[0] == hashlib.sha256(item.read_bytes()).hexdigest()
        if mode=="changed-main": main.write_bytes(b"changed main")
        elif mode=="changed-web": web.write_bytes(b"changed adapter")
        elif mode=="replaced-same-bytes":
            replacement=case/"replacement";replacement.write_bytes(main.read_bytes());replacement.replace(main)
        elif mode=="symlink-source":
            target=case/"target";target.write_bytes(main.read_bytes());main.unlink();main.symlink_to(target)
        elif mode=="missing-source": web.unlink()
        elif mode=="occupied-output": (out/main.name).write_bytes(b"foreign")
        mock=case/"bin";mock.mkdir()
        executable(mock/"python3", '''#!/bin/sh
set -eu
if [ "$#" -ge 3 ] && [ "$3" = copy ]; then
  case "$MODE" in
    late-identical-output) /bin/cp -- "$MOCK_MAIN" "$MOCK_OUT/main.pkg.tar.zst" ;;
    late-foreign-output) printf 'foreign late' > "$MOCK_OUT/main.pkg.tar.zst" ;;
  esac
  /usr/bin/python3 "$@"
  case "$MODE" in
    changed-copy) printf 'changed copied package' >"$MOCK_OUT/main.pkg.tar.zst" ;;
    symlink-copy) rm -- "$MOCK_OUT/web.pkg.tar.zst"; ln -s -- "$MOCK_WEB" "$MOCK_OUT/web.pkg.tar.zst" ;;
  esac
else
  exec /usr/bin/python3 "$@"
fi
''')
        env=dict(os.environ,PATH=str(mock)+os.pathsep+os.defpath,MOCK_MAIN=str(main),MOCK_WEB=str(web),MOCK_OUT=str(out),MODE=mode,MOCK_HERE=str(p.parent),MAIN_OWNER=receipt[0],WEB_OWNER=receipt[1])
        runner='''set -euo pipefail
HERE="$MOCK_HERE"; main="$MOCK_MAIN"; web="$MOCK_WEB"; out="$MOCK_OUT"; expected=1.2.3-1
main_owner="$MAIN_OWNER"; web_owner="$WEB_OWNER"
pair_owner="$(printf '%s\\n' "$main_owner" "$web_owner")"
review_pair() {
  local observed
  observed="$(python3 -B "$HERE/verify-output.py" receipt "$main" "$web")" || return 1
  test "$observed" = "$pair_owner"
}
'''+publication
        result=subprocess.run(["bash","-c",runner],env=env,capture_output=True,text=True)
        assert (result.returncode==0)==(mode=="exact"),(mode,result.stdout,result.stderr)
        assert (out/"qualification.txt").exists()==(mode=="exact"), mode
        if mode=="exact":
            subprocess.run(["sha256sum","-c","SHA256SUMS.txt"],cwd=out,check=True,capture_output=True)
            assert (out/main.name).read_bytes()==main.read_bytes()
            assert (out/web.name).read_bytes()==web.read_bytes()
        if mode=="occupied-output": assert (out/main.name).read_bytes()==b"foreign"
        if mode=="late-identical-output": assert (out/main.name).read_bytes()==main.read_bytes()
        if mode=="late-foreign-output": assert (out/main.name).read_bytes()==b"foreign late"
print("Arch pre-install package receipt and post-removal publication: eleven actual gate controls passed, including two late collisions.")

# Recheck the complete native artifact receipt in the host before upload.
# Real regular files and digest checks, not a hosted workflow or install.
with tempfile.TemporaryDirectory(prefix="menrva-arch-upload-") as td:
    base=Path(td)
    for mode in ("good","extra","missing","symlink","changed-package","rewritten-manifest",
                 "changed-pair-and-sums","bad-qualification","empty-dependencies","duplicate-marker","changed-image"):
        case=base/mode;case.mkdir()
        out=case/"artifacts";out.mkdir()
        names=["menrva-bin-1.2.3-1-x86_64.pkg.tar.zst","menrva-webview-bin-1.2.3-1-x86_64.pkg.tar.zst"]
        for name in names:(out/name).write_bytes(name.encode())
        def sums():
            (out/"SHA256SUMS.txt").write_text("".join(hashlib.sha256((out/name).read_bytes()).hexdigest()+"  "+name+"\n" for name in names))
        sums()
        (out/"qualification.txt").write_text("Exact Arch package pair: 1.2.3-1 (x86_64).\nNative x86_64 Arch package install, optional library dependency closure and remove passed. GUI/upgrade not tested.\n")
        (out/"container-image.txt").write_text("archlinux@sha256:"+"a"*64+"\n")
        (out/"webview-dependencies.txt").write_text("libc.so => /lib/libc.so\n")
        command=["python3","-B",str(p.with_name("verify-output.py")),"artifacts","--directory",str(out),"--version","1.2.3","--source",str(p.parent)]
        native=subprocess.check_output(command,text=True)
        log=case/"native.log";log.write_text("native output\n"+native)
        if mode=="extra":(out/"stale.pkg.tar.zst").write_bytes(b"foreign")
        elif mode=="missing":(out/names[1]).unlink()
        elif mode=="symlink":
            foreign=case/"foreign";foreign.write_bytes((out/names[0]).read_bytes());(out/names[0]).unlink();(out/names[0]).symlink_to(foreign)
        elif mode=="changed-package":(out/names[0]).write_bytes(b"changed")
        elif mode=="rewritten-manifest":(out/"SHA256SUMS.txt").write_text("bad\n")
        elif mode=="changed-pair-and-sums":(out/names[0]).write_bytes(b"changed");sums()
        elif mode=="bad-qualification":(out/"qualification.txt").write_text("not qualified\n")
        elif mode=="empty-dependencies":(out/"webview-dependencies.txt").write_text("")
        elif mode=="duplicate-marker":log.write_text(native+native)
        elif mode=="changed-image":(out/"container-image.txt").write_text("archlinux@sha256:"+"b"*64+"\n")
        result=subprocess.run(command+["--native-log",str(log)],capture_output=True,text=True)
        assert (result.returncode==0)==(mode=="good"),(mode,result.stdout,result.stderr)
print("Arch final native-to-host artifact inventory: eleven isolated receipt controls passed.")
