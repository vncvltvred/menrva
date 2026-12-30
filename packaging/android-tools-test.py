#!/usr/bin/env python3
"""Offline gate fixtures; no real SDK, Gradle, signing key or network access."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
HELPER = ROOT / "packaging/android-tools.sh"
NDK = "29.0.14206865"
TOOLS = ("aapt2", "zipalign", "apksigner")


def run_block(workflow, step):
    """Exercise the actual Gradle run block, with only a stub gradlew."""
    text = (ROOT / ".github/workflows" / workflow).read_text()
    marker = f"      - name: {step}\n"
    assert text.count(marker) == 1, (workflow, marker)
    start = text.index("        run: |\n", text.index(marker)) + len("        run: |\n")
    lines = []
    for line in text[start:].splitlines():
        if not line.strip():
            lines.append("")
        elif line.startswith("          "):
            lines.append(line[10:])
        else:
            break
    assert lines and any("./gradlew" in line for line in lines), workflow
    return "\n".join(lines) + "\n"


RELEASE_BUILD = run_block("release.yml", "Build")
CI_BUILD = run_block("ci.yml", "Full and Mini lint and local unit tests")


def executable(path, script="#!/bin/sh\nexit 88\n"):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(script)
    path.chmod(0o755)
    return path


class Fixture:
    def __init__(self, base):
        self.base = base
        self.sdk = base / "SDK with spaces"
        self.ndk = self.sdk / "ndk" / NDK
        self.llvm = self.ndk / "toolchains/llvm/prebuilt/linux-x86_64/bin"
        self.clang = executable(self.llvm / "clang")
        self.readelf = executable(self.llvm / "llvm-readelf")
        self.properties = self.ndk / "source.properties"
        self.properties.write_text(f"Pkg.Revision = {NDK}\r\n")
        self.older = self.toolset("35.0.0")
        self.latest = self.toolset("37.0.0")
        self.platform("37.0")
        self.platform("37.1")
        self.platform_marker = base / "sdkplatform"
        self.manager = executable(self.sdk / "cmdline-tools/latest/bin/sdkmanager", """#!/usr/bin/env bash
set -eu
if [[ "${2:-}" == "platforms;android-"* ]]; then
    printf '%s\n' "$@" >>"$SDKPLATFORM_MARKER"
    [[ $# == 3 && "$1" == --install && "$3" == --channel=0 ]]
    api="${2#platforms;android-}"
    [[ "$api" == 37.0 || "$api" == 37.1 ]]
    # No license input is allowed; the stub never performs real installation.
    if read -r answer; then exit 93; fi
    case "$REPAIR_PLATFORM" in
        repair) directory="$ANDROID_HOME/platforms/android-$api"
                mkdir -p "$directory"
                printf 'stub jar' >"$directory/android.jar"
                printf '<repository><localPackage path="platforms;android-%s"><type-details><api-level>%s</api-level><codename/></type-details></localPackage></repository>' "$api" "$api" >"$directory/package.xml" ;;
        noop) ;;
        fail) exit 19 ;;
        *) exit 91 ;;
    esac
    exit 0
fi
printf '%s\n' "$@" >"$SDKMANAGER_MARKER"
[[ $# == 2 && "$1" == --install && "$2" == "ndk;$NDK_VERSION" ]]
case "$REPAIR_NDK" in
    repair) mkdir -p "$(dirname "$MOCK_READELF")"
            printf '#!/bin/sh\nexit 88\n' >"$MOCK_READELF"
            chmod 755 "$MOCK_READELF" ;;
    repair-compiler) mkdir -p "$(dirname "$MOCK_CLANG")"
            printf '#!/bin/sh\nexit 88\n' >"$MOCK_CLANG"
            chmod 755 "$MOCK_CLANG" ;;
    noop) ;;
    fail) exit 19 ;;
    *) exit 91 ;;
esac
""")
        self.receipt = base / "GITHUB_ENV"
        self.receipt.write_text("EXISTING=unchanged\n")
        self.sdkmanager_marker = base / "sdkmanager"
        self.assembly_marker = base / "assembled"
        self.workspace = base / "checkout"
        self.workdir = self.workspace / "android"
        executable(self.workdir / "gradlew", """#!/bin/sh
printf '%s\n' "$@" >"$ASSEMBLY_MARKER"
exit 99
""")
        (self.workspace / "packaging").mkdir()
        shutil.copyfile(HELPER, self.workspace / "packaging/android-tools.sh")
        # Keep the memory policy deterministic while exercising the real awk
        # program in the CI run block; only redirect its /proc/meminfo input.
        self.meminfo = base / "meminfo"
        self.meminfo.write_text("MemTotal: 8388608 kB\nMemAvailable: 7340032 kB\n")
        executable(base / "bin/awk", """#!/bin/sh
if [ "$#" = 2 ] && [ "$2" = /proc/meminfo ]; then
    exec /usr/bin/awk "$1" "$MOCK_MEMINFO"
fi
exec /usr/bin/awk "$@"
""")
        self.env = {
            "PATH": str(base / "bin") + os.pathsep + os.defpath,
            "MOCK_MEMINFO": str(self.meminfo),
            "ANDROID_CI_LANE": "all",
            "ANDROID_HOME": str(self.sdk) + "/",
            "NDK_VERSION": NDK,
            "GITHUB_ENV": str(self.receipt),
            "GITHUB_WORKSPACE": str(self.workspace),
            "GITHUB_STEP_SUMMARY": str(base / "summary"),
            "GITHUB_OUTPUT": str(base / "output"),
            "SDKMANAGER_MARKER": str(self.sdkmanager_marker),
            "SDKPLATFORM_MARKER": str(self.platform_marker),
            "REPAIR_PLATFORM": "noop",
            "MOCK_READELF": str(self.readelf),
            "MOCK_CLANG": str(self.clang),
            "REPAIR_NDK": "noop",
            "ASSEMBLY_MARKER": str(self.assembly_marker),
            "VERSION": "1.2.3-beta.2", "BUILD": "1020301",
            "MINI_VERSION": "0.2.3", "MINI_BUILD": "20399",
        }

    def platform(self, api):
        directory = self.sdk / "platforms" / f"android-{api}"
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "android.jar").write_text("stub jar")
        (directory / "package.xml").write_text(
            f'<repository><localPackage path="platforms;android-{api}">'
            f'<type-details><api-level>{api}</api-level><codename/></type-details>'
            '</localPackage></repository>')
        return directory

    def toolset(self, version):
        directory = self.sdk / "build-tools" / version
        for tool in TOOLS:
            executable(directory / tool)
        return directory

    def prepare(self, want=True, repair="noop", *, ci=False):
        mode = "prepare-ci" if ci else "prepare"
        result = subprocess.run(["bash", str(HELPER), mode],
                                env=dict(self.env, REPAIR_NDK=repair), capture_output=True, text=True)
        assert (result.returncode == 0) == want, (result.stdout, result.stderr)
        if want:
            receipt = dict(line.split("=", 1) for line in self.receipt.read_text().splitlines())
            expected = {"EXISTING": "unchanged", "ANDROID_NDK_HOME": str(self.ndk)}
            if not ci:
                expected.update(MENRVA_ANDROID_BUILD_TOOLS=str(self.latest),
                                MENRVA_ANDROID_READELF=str(self.readelf))
            assert receipt == expected, receipt
            self.env.update(receipt)
        else:
            assert self.receipt.read_text() == "EXISTING=unchanged\n"
        return result

    def check_assembly(self, want, *, ci=False, heaps=(1536, 4096), lane="all"):
        block = CI_BUILD if ci else RELEASE_BUILD
        self.assembly_marker.unlink(missing_ok=True)
        result = subprocess.run(["bash", "-e", "-c", block], cwd=self.workdir,
                                env=dict(self.env, ANDROID_CI_LANE=lane), capture_output=True, text=True)
        if want:
            # Stop at the stub, before any real Gradle work.
            assert result.returncode == 99 and self.assembly_marker.is_file(), result.stderr
            args = self.assembly_marker.read_text().splitlines()
            if ci:
                gradle_heap, kotlin_heap = heaps
                expected_tasks = {
                    "full": [":app:lintFullRelease", ":app:testFullDebugUnitTest", "--rerun"],
                    "mini": [":app:lintMiniRelease", ":app:testMiniDebugUnitTest", "--rerun",
                             ":mini-ui:testDebugUnitTest", "--rerun"],
                    "all": [":app:lintFullRelease", ":app:lintMiniRelease",
                            ":app:testFullDebugUnitTest", "--rerun", ":app:testMiniDebugUnitTest", "--rerun",
                            ":mini-ui:testDebugUnitTest", "--rerun"],
                }[lane]
                assert args == ["--no-daemon", "--continue", "--max-workers=1", "--no-parallel", "--no-configuration-cache",
                                f"-Dorg.gradle.jvmargs=-Xmx{gradle_heap}m -Dfile.encoding=UTF-8",
                                f"-Pkotlin.daemon.jvmargs=-Xmx{kotlin_heap}m",
                                *expected_tasks,
                                "-Pprocraft.abis=x86_64", "-Pprocraft.mini=true"], args
                assert not (self.workspace / "dist").exists(), "CI staged package output"
            else:
                assert ":app:assembleFullRelease" in args
                assert ":app:assembleMiniRelease" in args and "-Pprocraft.abis=arm64-v8a" in args
        else:
            assert result.returncode != 0 and not self.assembly_marker.exists(), (result.stdout, result.stderr)
            assert not (self.workspace / "dist").exists(), "staged output before the gate"


    def check_ci_receipts(self, missing="none", lane="all"):
        # Feed the actual CI shell and verifier synthetic JUnit XML after a successful stub
        # Gradle run. This proves the gate, not the native Android tests.
        shutil.copyfile(ROOT / "packaging/android-ci-unit-receipts.py",
                        self.workspace / "packaging/android-ci-unit-receipts.py")
        executable(self.workdir / "gradlew", """#!/bin/sh
set -eu
printf '%s\\n' "$@" >"$ASSEMBLY_MARKER"
python3 - <<'PY'
import os
from pathlib import Path
import runpy
import xml.etree.ElementTree as ET
root = Path(os.environ["GITHUB_WORKSPACE"])
verifier = runpy.run_path(str(root / "packaging/android-ci-unit-receipts.py"))
tasks = {task: verifier["TASKS"][task] for task in verifier["LANES"][os.environ["ANDROID_CI_LANE"]]}
mode = os.environ["MOCK_RECEIPTS"]
omit = {
    "new-full-method": (":app:testFullDebugUnitTest", "CanvasInfoTextDraftTest"),
    "new-mini-method": (":app:testMiniDebugUnitTest", "ActiveModelThumbnailOwnerTest"),
    "new-library-method": (":mini-ui:testDebugUnitTest", "MiniCanvasInfoDiskTest"),
    "full-camera-method": (":app:testFullDebugUnitTest", "CameraCaptureRegistryTest"),
    "mini-reach-method": (":app:testMiniDebugUnitTest", "MiniCanvasInfoReachTest"),
    "library-camera-method": (":mini-ui:testDebugUnitTest", "MiniActionsAddTest"),
}.get(mode)
for task, (directory, classes) in tasks.items():
    for index, (name, required) in enumerate(classes.items()):
        first_library = task == ":mini-ui:testDebugUnitTest" and index == 0
        if first_library and mode == "missing":
            continue
        methods = required.methods[1:] if omit == (task, name.rsplit(".", 1)[1]) else required.methods
        suite = ET.Element("testsuite", name=name, tests=str(len(methods)),
                           failures="0", errors="0", skipped="0")
        for method in methods:
            method = f"{method}[{required.sdk}]" if required.sdk else method
            ET.SubElement(suite, "testcase", classname=name, name=method)
        output = directory
        if (mode == "new-library-wrong-root" and task == ":mini-ui:testDebugUnitTest"
                and name.endswith(".MiniCanvasInfoDiskTest")):
            output = verifier["TASKS"][":app:testFullDebugUnitTest"][0]
        path = root / output / f"TEST-{name}.xml"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(ET.tostring(suite))
        if first_library and mode == "stale":
            os.utime(path, ns=(1, 1))
PY
""")
        result = subprocess.run(["bash", "-e", "-c", CI_BUILD], cwd=self.workdir,
                                env=dict(self.env, MOCK_RECEIPTS=missing, ANDROID_CI_LANE=lane), capture_output=True, text=True)
        assert self.assembly_marker.is_file(), result.stderr
        assert (result.returncode == 0) == (missing == "none"), (result.stdout, result.stderr)
        if missing == "none":
            for task in {
                "full": (":app:testFullDebugUnitTest",),
                "mini": (":app:testMiniDebugUnitTest", ":mini-ui:testDebugUnitTest"),
                "all": (":app:testFullDebugUnitTest", ":app:testMiniDebugUnitTest", ":mini-ui:testDebugUnitTest"),
            }[lane]:
                assert task in result.stdout
            assert "required named local tests passed in fresh XML" in result.stdout
        else:
            task = {"new-full-method": ":app:testFullDebugUnitTest",
                    "new-mini-method": ":app:testMiniDebugUnitTest",
                    "full-camera-method": ":app:testFullDebugUnitTest",
                    "mini-reach-method": ":app:testMiniDebugUnitTest"}.get(missing, ":mini-ui:testDebugUnitTest")
            assert task in result.stderr, result.stderr
            assert "Android unit receipts refused" in result.stderr, result.stderr
            if missing.endswith("-method"):
                assert "required test not uniquely executed" in result.stderr, result.stderr
        assert not list(self.workspace.rglob("*.apk"))
        assert not (self.workspace / "dist").exists()


def main():
    cases = 0
    with tempfile.TemporaryDirectory(prefix="menrva-android-gate-") as temporary:
        root = Path(temporary)
        def fixture(label):
            nonlocal cases
            cases += 1
            return Fixture(root / label)

        f = fixture("complete")
        f.prepare()
        assert not f.sdkmanager_marker.exists()
        # A later higher installation must not change the selected tools.
        (f.sdk / "build-tools/38.0.0").mkdir()
        f.check_assembly(want=True)

        # Both release and CI must use the exact compile SDK minors, without
        # upgrading runtime SDKs or accepting licenses in another subprocess.
        for ci in (False, True):
            prefix = "ci" if ci else "release"
            f = fixture(prefix + "-platforms-complete")
            f.prepare(ci=ci)
            assert not f.platform_marker.exists()
            f.check_assembly(want=True, ci=ci)

            for api in ("37.0", "37.1"):
                for mode in ("repair", "noop", "fail", "manager-missing"):
                    f = fixture(prefix + "-platform-" + api + "-" + mode)
                    shutil.rmtree(f.sdk / "platforms" / f"android-{api}")
                    f.platform("37.2")
                    f.env["REPAIR_PLATFORM"] = mode
                    if mode == "manager-missing":
                        f.manager.unlink()
                    f.prepare(want=(mode == "repair"), ci=ci)
                    if mode != "manager-missing":
                        assert f.platform_marker.read_text().splitlines() == [
                            "--install", f"platforms;android-{api}", "--channel=0"]
                    else:
                        assert not f.platform_marker.exists()
                    assert not f.sdkmanager_marker.exists()
                    f.check_assembly(want=(mode == "repair"), ci=ci)

                for mode in ("vanished", "empty-jar", "wrong-id", "wrong-api",
                             "preview", "malformed"):
                    f = fixture(prefix + "-platform-check-" + api + "-" + mode)
                    f.prepare(ci=ci)
                    directory = f.sdk / "platforms" / f"android-{api}"
                    metadata = directory / "package.xml"
                    other = "37.1" if api == "37.0" else "37.0"
                    if mode == "vanished":
                        shutil.rmtree(directory)
                    elif mode == "empty-jar":
                        (directory / "android.jar").write_text("")
                    elif mode == "wrong-id":
                        metadata.write_text(metadata.read_text().replace(
                            f"platforms;android-{api}", f"platforms;android-{other}"))
                    elif mode == "wrong-api":
                        metadata.write_text(metadata.read_text().replace(
                            f"<api-level>{api}</api-level>", f"<api-level>{other}</api-level>"))
                    elif mode == "preview":
                        metadata.write_text(metadata.read_text().replace(
                            "<codename/>", "<codename>Preview</codename>"))
                    else:
                        metadata.write_text("<malformed")
                    f.check_assembly(want=False, ci=ci)
                    assert not f.platform_marker.exists(), "check phase attempted installation"

        # Missing or non-executable tools in the selected SDK/NDK fail
        # preparation even if a lower SDK Build-Tools directory is complete.
        for name in (*TOOLS, "llvm-readelf", "clang"):
            for mode in ("missing", "nonexec", "directory"):
                f = fixture(name + "-" + mode)
                path = f.llvm / name if name in ("llvm-readelf", "clang") else f.latest / name
                if mode == "nonexec":
                    path.chmod(0o644)
                else:
                    path.unlink()
                    if mode == "directory":
                        path.mkdir()
                f.prepare(want=False)
                f.check_assembly(want=False)
                if name in ("llvm-readelf", "clang"):
                    assert f.sdkmanager_marker.read_text().splitlines() == ["--install", f"ndk;{NDK}"]
                else:
                    assert not f.sdkmanager_marker.exists()

        for mode in ("repair", "fail"):
            f = fixture("ndk-" + mode)
            f.readelf.unlink()
            result = f.prepare(want=(mode == "repair"), repair=mode)
            if mode == "fail":
                assert result.returncode == 19
            assert f.sdkmanager_marker.read_text().splitlines() == ["--install", f"ndk;{NDK}"]
            f.check_assembly(want=(mode == "repair"))

        f = fixture("wrong-revision")
        f.properties.write_text("Pkg.Revision = 29.0.1\n")
        f.prepare(want=False)
        f.check_assembly(want=False)

        f = fixture("no-sdk")
        shutil.rmtree(f.sdk / "build-tools")
        f.prepare(want=False)
        f.check_assembly(want=False)

        f = fixture("old-tools")
        shutil.rmtree(f.sdk / "build-tools")
        f.toolset("34.0.0")
        f.prepare(want=False)
        f.check_assembly(want=False)

        # Recheck the selected paths in the actual assembly shell, not only
        # the earlier preparation step. A newer complete version cannot
        # mask a vanished verifier from the accepted toolset.
        for name in (*TOOLS, "llvm-readelf", "clang"):
            f = fixture("vanished-" + name)
            f.prepare()
            f.toolset("38.0.0")
            path = f.llvm / name if name in ("llvm-readelf", "clang") else f.latest / name
            path.unlink()
            f.check_assembly(want=False)
            assert not f.sdkmanager_marker.exists()

        f = fixture("wrong-readelf-receipt")
        f.prepare()
        f.env["MENRVA_ANDROID_READELF"] = str(f.clang)
        f.check_assembly(want=False)

        f = fixture("wrong-build-tools-receipt")
        f.prepare()
        f.env["MENRVA_ANDROID_BUILD_TOOLS"] = str(f.llvm)
        f.check_assembly(want=False)

        # CI is a compile/test route: the release-only verifier executables
        # are not prerequisites and it must not schedule either APK assembly.
        f = fixture("ci-compiler-without-release-tools")
        shutil.rmtree(f.sdk / "build-tools")
        f.readelf.unlink()
        f.prepare(ci=True)
        assert not f.sdkmanager_marker.exists()
        f.check_assembly(want=True, ci=True)
        f.check_assembly(want=False)  # cannot reuse a CI receipt for release

        # Both exact memory cutoffs select the large heap; either one KiB
        # short selects the conservative heap. Missing meminfo fields also
        # take the conservative branch instead of assuming a large runner.
        for label, total, available, heaps in (
                ("public", 16 * 1024**2, 14 * 1024**2, (3072, 6144)),
                ("cutoff", 12 * 1024**2, 11 * 1024**2, (3072, 6144)),
                ("total-below", 12 * 1024**2 - 1, 11 * 1024**2, (1536, 4096)),
                ("available-below", 16 * 1024**2, 11 * 1024**2 - 1, (1536, 4096)),
                ("missing-fields", 16 * 1024**2, None, (1536, 4096))):
            f = fixture("ci-memory-" + label)
            f.meminfo.write_text(f"MemTotal: {total} kB\n" +
                                 (f"MemAvailable: {available} kB\n" if available is not None else ""))
            f.prepare(ci=True)
            f.check_assembly(want=True, ci=True, heaps=heaps)
        f = fixture("ci-memory-unreadable")
        f.prepare(ci=True)
        f.meminfo.unlink()
        f.check_assembly(want=False, ci=True)

        for mode in ("none", "missing", "stale", "new-full-method", "new-mini-method",
                     "new-library-method", "new-library-wrong-root", "full-camera-method",
                     "mini-reach-method", "library-camera-method"):
            f = fixture("ci-xml-" + mode)
            f.prepare(ci=True)
            f.check_ci_receipts(missing=mode)

        # Exercise actual lane-specific task commands and exact per-root receipts.
        for lane, modes in (
                ("full", ("none", "new-full-method", "full-camera-method")),
                ("mini", ("none", "missing", "stale", "new-mini-method", "new-library-method",
                          "new-library-wrong-root", "mini-reach-method", "library-camera-method"))):
            f = fixture("ci-lane-" + lane)
            f.prepare(ci=True)
            f.check_assembly(want=True, ci=True, lane=lane)
            for mode in modes:
                f = fixture("ci-lane-" + lane + "-" + mode)
                f.prepare(ci=True)
                f.check_ci_receipts(missing=mode, lane=lane)
        f = fixture("ci-unknown-lane")
        f.prepare(ci=True)
        f.check_assembly(want=False, ci=True, lane="unexpected")

        for mode in ("missing", "nonexec", "directory"):
            f = fixture("ci-compiler-" + mode)
            if mode == "nonexec":
                f.clang.chmod(0o644)
            else:
                f.clang.unlink()
                if mode == "directory":
                    f.clang.mkdir()
            f.prepare(want=False, ci=True)
            f.check_assembly(want=False, ci=True)
        f = fixture("ci-repair-compiler")
        f.clang.unlink()
        f.prepare(repair="repair-compiler", ci=True)
        assert f.sdkmanager_marker.read_text().splitlines() == ["--install", f"ndk;{NDK}"]
        f.check_assembly(want=True, ci=True)
        f = fixture("ci-wrong-revision")
        f.properties.write_text("Pkg.Revision = 29.0.1\n")
        f.prepare(want=False, ci=True)
        f.check_assembly(want=False, ci=True)
        f = fixture("ci-vanished-compiler")
        f.prepare(ci=True)
        f.clang.unlink()
        f.check_assembly(want=False, ci=True)
        f = fixture("ci-wrong-ndk-receipt")
        f.prepare(ci=True)
        f.env["ANDROID_NDK_HOME"] = str(f.sdk)
        f.check_assembly(want=False, ci=True)
        f = fixture("ci-no-receipt")
        f.check_assembly(want=False, ci=True)

    # Release still requires all exact native/package verifiers; CI now uses
    # only the compiler receipt (and exact compile SDKs), keeping standalone verifier self-tests.
    release = (ROOT / ".github/workflows/release.yml").read_text()
    ci = (ROOT / ".github/workflows/ci.yml").read_text()
    assert "run: bash packaging/android-tools.sh prepare\n" in release
    assert "run: bash packaging/android-tools.sh prepare-ci\n" in ci
    assert '--readelf "$MENRVA_ANDROID_READELF" --zipalign "$MENRVA_ANDROID_BUILD_TOOLS/zipalign"' in release
    assert 'ls "$ANDROID_HOME/build-tools"' not in release
    assert 'ls -d "$ANDROID_HOME"/build-tools' not in release
    assert 'android-native-symbols.py "$GITHUB_WORKSPACE/dist" --readelf "$MENRVA_ANDROID_READELF"' in release
    assert 'android-release-verify.py "$GITHUB_WORKSPACE/dist" "$MENRVA_ANDROID_BUILD_TOOLS/aapt2"' in release
    assert 'apksigner="$MENRVA_ANDROID_BUILD_TOOLS/apksigner"' in release
    assert ":app:assemble" not in ci and "--apk " not in ci
    assert "--readelf " not in ci and "app-full-release.apk" not in ci
    for verifier in ("android-release-verify", "android-native-symbols", "android-elf-alignment"):
        assert f"python3 packaging/{verifier}.py --self-test" in ci
    for lane in ("full", "mini", "all"):
        output = ("      " + lane + ": " + "$" + "{{ matrix.lane == '" + lane +
                  "' && job.status == 'success' && steps.verified.outputs.sha || '' }}")
        assert output in ci, "a failed/cancelled lane must not attest even if its receipt step ran"

    gate = ci.split("      - name: Verify Android lane outcomes\n", 1)[1]
    gate = gate.split("        run: |\n", 1)[1]
    gate_shell = "\n".join(line[10:] for line in gate.splitlines() if line.startswith("          "))
    sha = "a" * 40
    for private in ("true", "false", "unexpected"):
        for result in ("success", "failure", "cancelled", "skipped", ""):
            for full in ("", sha, "wrong"):
                for mini in ("", sha, "wrong"):
                    for serial in ("", sha, "wrong"):
                        want = result == "success" and (
                            (private == "true" and (full, mini, serial) == ("", "", sha)) or
                            (private == "false" and (full, mini, serial) == (sha, sha, "")))
                        passed = subprocess.run(
                            ["bash", "-c", gate_shell],
                            env=dict(os.environ, PRIVATE=private, RESULT=result, GITHUB_SHA=sha,
                                     FULL_SHA=full, MINI_SHA=mini, ALL_SHA=serial),
                            capture_output=True, text=True).returncode == 0
                        assert passed == want, (private, result, full, mini, serial)
    print(f"Android tool preflight: {cases} offline SDK/NDK cases and both real Gradle entry blocks passed (stub Gradle only).")


if __name__ == "__main__":
    main()
