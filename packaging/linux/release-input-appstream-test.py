#!/usr/bin/env python3
"""Offline portable AppStream identity, including exact selected-tag workflow admission."""
import io
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tarfile
import tempfile
import xml.etree.ElementTree as ET

import appstream
import release_input as release

ROOT = Path(__file__).resolve().parents[2]
LINUX = ROOT / "packaging/linux"
VARIANTS = release.APPSTREAM
DESKTOP = (LINUX / "procraft.desktop").read_bytes()


def archive(directory, version, arch, entries, *, overrides=None):
    directory.mkdir()
    root = f"menrva-{version}-linux-{arch}"
    path = directory / (root + ".tar.gz")
    names = {"bin/menrva", "lib/procraft/libprocraft_web_view.so",
             "share/applications/procraft.desktop", "share/mime/packages/procraft.xml",
             "share/doc/procraft/papirus/README.md"}
    names.update(f"share/doc/procraft/{n}" for n in
                 ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"))
    names.update(f"share/icons/hicolor/{n}x{n}/apps/menrva.png" for n in release.EDGES)
    with tarfile.open(path, "w:gz") as tar:
        for name in sorted(names):
            data = DESKTOP if name.endswith("procraft.desktop") else b"fixture"
            if name.startswith(("bin/", "lib/")):
                elf = bytearray(64)
                elf[:6] = b"\x7fELF\x02\x01"
                elf[18:20] = release.ARCH[arch].to_bytes(2, "little")
                data = bytes(elf)
            data = (overrides or {}).get(name, data)
            member = tarfile.TarInfo(root + "/" + name)
            member.size = len(data)
            tar.addfile(member, io.BytesIO(data))
        for name, data in entries:
            member = tarfile.TarInfo(root + "/" + name)
            if data is None:
                member.type = tarfile.DIRTYPE
                tar.addfile(member)
            else:
                member.size = len(data)
                tar.addfile(member, io.BytesIO(data))
    sums = directory / "SHA256SUMS.txt"
    sums.write_text(release.digest(path) + "  " + path.name + "\n")
    return path, sums


def assert_admission(path, sums, version, arch, source, allowed, reason=""):
    assert release.checksum(sums, path) == release.digest(path)
    before = path.read_bytes(), sums.read_bytes()
    try:
        found = release.inspect(path, version, arch, selected_source=source)
    except ValueError as error:
        assert not allowed and reason in str(error), (version, source, error)
    else:
        assert allowed, (version, source, found)
    assert (path.read_bytes(), sums.read_bytes()) == before


def stage_metadata(source, root):
    # Invoke the real selected release renderer, not a test imitation.
    desktop = root / "usr/share/applications/procraft.desktop"
    desktop.parent.mkdir(parents=True)
    desktop.write_bytes(DESKTOP)
    subprocess.run([sys.executable, "-B", str(source / "packaging/linux/appstream.py"),
                    str(root)], check=True)
    return [(name, (root / "usr" / name).read_bytes()) for name in VARIANTS]


def main():
    workflow = runpy.run_path(str(ROOT / "packaging/distro-tag-test.py"))
    blocks = {name: workflow["admission"](name, step) for name, step in workflow["STEPS"].items()}
    arch = "aarch64" if os.uname().machine in ("aarch64", "arm64") else "x86_64"
    with tempfile.TemporaryDirectory(prefix="menrva-appstream-archive-") as td:
        root = Path(td)
        home = root / "home"; home.mkdir()
        scratch = root / "tmp"; scratch.mkdir()
        bin_dir = root / "bin"; bin_dir.mkdir()
        env = {"PATH": str(bin_dir) + os.pathsep + os.defpath,
               "HOME": str(home), "TMPDIR": str(scratch), "RUNNER_TEMP": str(scratch), "LC_ALL": "C",
               "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
               "GIT_AUTHOR_NAME": "Fixture", "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
               "GIT_COMMITTER_NAME": "Fixture", "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
               "GIT_TERMINAL_PROMPT": "0", "GITHUB_REPOSITORY": "fixture/repo", "ARCH": arch}
        if os.uname().machine != arch:
            uname = bin_dir / "uname"
            uname.write_text(f'#!/bin/sh\n[ "$1" = -m ] || exit 96\nprintf "%s\\n" "{arch}"\n')
            uname.chmod(0o755)
        gh = bin_dir / "gh"
        gh.write_text("""#!/usr/bin/env python3
import os, shutil, sys
from pathlib import Path
args = sys.argv[1:]
assert args[:2] == ["release", "download"] and args[2] == os.environ["TAG"]
assert args[3:6] == ["--repo", "fixture/repo", "--dir"] and args[7] == "--pattern"
assert args[9:] == ["--pattern", "SHA256SUMS.txt"]
destination = Path(args[6])
assert destination == Path("input") or (destination.parent == Path(os.environ["RUNNER_TEMP"]) and destination.name.startswith("menrva-arch-input."))
fixture = Path(os.environ["FIXTURE_RELEASE"])
for name in (args[8], args[10]):
    shutil.copyfile(fixture / name, destination / name)
""")
        gh.chmod(0o755)
        source = root / "selected"
        source.mkdir()
        def git(*args):
            return subprocess.check_output(["git", "-C", str(source), *args],
                                           env=env, text=True).strip()
        git("init", "-q", "-b", "main")
        # Keep real packagers and release-name checks. Three local tags model
        # pre-AppStream, older component content, and the current component.
        files = ("packaging/release-name.sh", "packaging/linux/release_input.py",
                 "packaging/linux/package.sh", "packaging/linux/procraft.desktop",
                 "packaging/linux/arch/prepare.py", "packaging/linux/arch/PKGBUILD.in",
                 "packaging/linux/rpm/build.py", "packaging/linux/flatpak/prepare.py",
                 "packaging/linux/snap/prepare.py", "desktop/src/web_view/loader.rs")
        for file in files:
            out = source / file
            out.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / file, out)
        producer = source / "packaging/linux/package.sh"
        current_producer = producer.read_text()
        line = 'python3 "$HERE/appstream.py" "$STAGE"\n'
        assert current_producer.count(line) == 1
        producer.write_text(current_producer.replace(line, ""))
        def tag(version):
            git("add", ".")
            git("commit", "-qm", version)
            git("tag", "v" + version)
        tag("1.2.1")
        producer.write_text(current_producer)
        renderer = source / "packaging/linux/appstream.py"
        component = source / "packaging/linux/menrva.metainfo.xml"
        shutil.copyfile(LINUX / "appstream.py", renderer)
        original_component = (LINUX / component.name).read_bytes()
        older_component = ET.fromstring(original_component)
        older_component.find("summary").text = "Former release study metadata"
        component.write_bytes(ET.tostring(older_component, encoding="utf-8", xml_declaration=True))
        tag("1.2.2")
        older = stage_metadata(source, root / "older-stage")
        component.write_bytes(original_component)
        tag("1.2.3")
        current = stage_metadata(source, root / "current-stage")
        assert older != current
        modern = next(name for name, legacy in VARIANTS.items() if not legacy)
        legacy = next(name for name, legacy in VARIANTS.items() if legacy)
        current_bytes = dict(current)
        assert current_bytes[modern] == appstream.render(False)
        assert current_bytes[legacy] == appstream.render(True)
        assert original_component != current_bytes[modern]

        positives = 0
        refusals = 0
        for target in release.ARCH:
            positives_path = root / (target + "-direct")
            path, sums = archive(positives_path, "1.2.3", target, current)
            assert_admission(path, sums, "1.2.3", target, source, True)
            assert_admission(path, sums, "1.2.3", target, None, True)
            positives += 2
            for name in ("share/doc/procraft/NOTICE", "share/mime/packages/procraft.xml",
                         "share/icons/hicolor/64x64/apps/menrva.png", "share/doc/procraft/papirus/README.md"):
                path, sums = archive(root / f"{target}-zero-{name.rsplit('/', 1)[-1]}",
                                     "1.2.3", target, current, overrides={name: b""})
                assert_admission(path, sums, "1.2.3", target, source, False, "empty required")
                assert_admission(path, sums, "1.2.3", target, None, False, "empty required")
                refusals += 2
            path, sums = archive(root / f"{target}-optional-empty", "1.2.3", target,
                                 current + [("share/optional-empty.txt", b"")])
            assert_admission(path, sums, "1.2.3", target, source, True)
            positives += 1
            for label, entries, reason in (
                ("swapped", [(modern, current_bytes[legacy]), (legacy, current_bytes[modern])], "differs"),
                ("raw", [(modern, original_component), (legacy, current_bytes[legacy])], "differs"),
                ("stale", older, "differs"),
                ("same-size", [(modern, current_bytes[modern].replace(b"Menrva", b"Xenrva", 1)),
                               (legacy, current_bytes[legacy])], "differs"),
                ("missing-legacy", [(modern, current_bytes[modern])], "missing"),
                ("missing-modern", [(legacy, current_bytes[legacy])], "missing"),
                ("directory", [(modern, None), (legacy, current_bytes[legacy])], "non-regular"),
                ("duplicate", current + [current[0]], "duplicate"),
                ("empty", [], "missing"),
            ):
                path, sums = archive(root / f"{target}-{label}", "1.2.3", target, entries)
                assert_admission(path, sums, "1.2.3", target, source, False, reason)
                refusals += 1
                if label != "empty":
                    assert_admission(path, sums, "1.2.3", target, None, False, reason)
                    refusals += 1
                else:
                    assert_admission(path, sums, "1.2.3", target, None, True)
                    positives += 1
            path, sums = archive(root / (target + "-older"), "1.2.2", target, older)
            git("checkout", "-q", "--detach", "refs/tags/v1.2.2")
            assert_admission(path, sums, "1.2.2", target, source, True)
            positives += 1
            git("checkout", "-q", "--detach", "refs/tags/v1.2.1")
            path, sums = archive(root / (target + "-pre"), "1.2.1", target, [])
            assert_admission(path, sums, "1.2.1", target, source, True)
            positives += 1
            path, sums = archive(root / (target + "-pre-unexpected"), "1.2.1", target, current)
            assert_admission(path, sums, "1.2.1", target, source, False, "absent from selected")
            refusals += 1
            git("checkout", "-q", "--detach", "refs/tags/v1.2.3")
            renderer.unlink()
            path, sums = archive(root / (target + "-incomplete-source"), "1.2.3", target, current)
            assert_admission(path, sums, "1.2.3", target, source, False, "incomplete selected source")
            git("restore", "--", str(renderer.relative_to(source)))
            refusals += 1

        # Model the workflow-owned sparse checkout with just the verifier,
        # separately from the selected checkout. Execute actual workflow shell
        # steps through local tag selection and real archive admission/recipe
        # preparation, with no network, native package tools or runner jobs.
        verifier = source / ".menrva-workflow-admission/packaging/linux/release_input.py"
        verifier.parent.mkdir(parents=True)
        shutil.copyfile(LINUX / "release_input.py", verifier)
        shutil.copyfile(LINUX / "installed-assets.py", verifier.with_name("installed-assets.py"))
        workflow_cases = 0
        for label, version, entries, allowed in (
            ("current", "1.2.3", current, True),
            ("stale", "1.2.3", older, False),
            ("missing", "1.2.3", [], False),
            ("older", "1.2.2", older, True),
            ("pre", "1.2.1", [], True),
        ):
            git("checkout", "-q", "--detach", "refs/tags/v" + version)
            fixtures = {}
            for target in ("x86_64", arch):
                if target not in fixtures:
                    location = root / f"workflow-{label}-{target}"
                    archive(location, version, target, entries)
                    fixtures[target] = location
            for job, block in blocks.items():
                # Flatpak/Snap were added after AppStream. Test the genuinely
                # supported historical pre-AppStream Arch/RPM preparation only.
                if label == "pre" and job not in ("linux-arch", "linux-rpm"):
                    continue
                target = "x86_64" if job == "linux-arch" else arch
                receipt = root / f"{label}-{job}.env"
                result = subprocess.run(["bash", "-c", block], cwd=source,
                                        env=dict(env, TAG="v" + version, GITHUB_ENV=str(receipt),
                                                 FIXTURE_RELEASE=str(fixtures[target])),
                                        capture_output=True, text=True, timeout=20)
                if allowed:
                    assert result.returncode == 0 and receipt.is_file(), (label, job, result.stderr)
                    assert "selected source metadata:" in result.stdout, (label, job, result.stdout)
                    expected = "pre-AppStream absence" if label == "pre" else "exact legacy and modern"
                    assert expected in result.stdout
                else:
                    assert result.returncode != 0 and not receipt.exists(), (label, job, result.stdout)
                    assert "archive AppStream metadata differs" in result.stderr or "missing legacy or modern" in result.stderr
                    assert not (source / "recipe").exists(), (label, job)
                for folder in ("input", "artifacts", "recipe"):
                    if (source / folder).exists():
                        shutil.rmtree(source / folder)
                workflow_cases += 1
        print(f"AppStream archive identity: {positives} helper acceptances, {refusals} refusals, "
              f"{workflow_cases} actual exact-tag workflow admission blocks passed (local fixtures only).")


if __name__ == "__main__":
    main()
