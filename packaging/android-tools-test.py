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
    """Exercise the actual assembly run block, with only a stub gradlew."""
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


BUILD = [run_block("release.yml", "Build"), run_block("ci.yml", "Release APK and lint")]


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
        self.manager = executable(self.sdk / "cmdline-tools/latest/bin/sdkmanager", """#!/usr/bin/env bash
set -eu
printf '%s\n' "$@" >"$SDKMANAGER_MARKER"
[[ $# == 2 && "$1" == --install && "$2" == "ndk;$NDK_VERSION" ]]
case "$REPAIR_NDK" in
    repair) mkdir -p "$(dirname "$MOCK_READELF")"
            printf '#!/bin/sh\nexit 88\n' >"$MOCK_READELF"
            chmod 755 "$MOCK_READELF" ;;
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
        self.env = {
            "PATH": os.defpath,
            "ANDROID_HOME": str(self.sdk) + "/",
            "NDK_VERSION": NDK,
            "GITHUB_ENV": str(self.receipt),
            "GITHUB_WORKSPACE": str(self.workspace),
            "GITHUB_STEP_SUMMARY": str(base / "summary"),
            "GITHUB_OUTPUT": str(base / "output"),
            "SDKMANAGER_MARKER": str(self.sdkmanager_marker),
            "MOCK_READELF": str(self.readelf),
            "REPAIR_NDK": "noop",
            "ASSEMBLY_MARKER": str(self.assembly_marker),
            "VERSION": "1.2.3-beta.2", "BUILD": "1020301",
            "MINI_VERSION": "0.2.3", "MINI_BUILD": "20399",
        }

    def toolset(self, version):
        directory = self.sdk / "build-tools" / version
        for tool in TOOLS:
            executable(directory / tool)
        return directory

    def prepare(self, want=True, repair="noop"):
        result = subprocess.run(["bash", str(HELPER), "prepare"],
                                env=dict(self.env, REPAIR_NDK=repair), capture_output=True, text=True)
        assert (result.returncode == 0) == want, (result.stdout, result.stderr)
        if want:
            receipt = dict(line.split("=", 1) for line in self.receipt.read_text().splitlines())
            assert receipt == {
                "EXISTING": "unchanged",
                "ANDROID_NDK_HOME": str(self.ndk),
                "MENRVA_ANDROID_BUILD_TOOLS": str(self.latest),
                "MENRVA_ANDROID_READELF": str(self.readelf),
            }, receipt
            self.env.update(receipt)
        else:
            assert self.receipt.read_text() == "EXISTING=unchanged\n"
        return result

    def check_assembly(self, want):
        for index, block in enumerate(BUILD):
            self.assembly_marker.unlink(missing_ok=True)
            result = subprocess.run(["bash", "-e", "-c", block], cwd=self.workdir,
                                    env=self.env, capture_output=True, text=True)
            if want:
                # Stop at the stub, before any packaging or verification.
                assert result.returncode == 99 and self.assembly_marker.is_file(), result.stderr
                args = self.assembly_marker.read_text().splitlines()
                assert ":app:assembleFullRelease" in args
                if index == 0:
                    assert ":app:assembleMiniRelease" in args and "-Pprocraft.abis=arm64-v8a" in args
                else:
                    assert ":app:lintFullRelease" in args
            else:
                assert result.returncode != 0 and not self.assembly_marker.exists(), (result.stdout, result.stderr)
                assert not (self.workspace / "dist").exists(), "release staged output before the gate"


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

    # All real consumers must use the selected paths, not select a different
    # toolset or fall back to an unpinned executable after assembly.
    release = (ROOT / ".github/workflows/release.yml").read_text()
    ci = (ROOT / ".github/workflows/ci.yml").read_text()
    for text in (release, ci):
        assert "run: bash packaging/android-tools.sh prepare" in text
        assert "--readelf \"$MENRVA_ANDROID_READELF\" --zipalign \"$MENRVA_ANDROID_BUILD_TOOLS/zipalign\"" in text
        assert 'ls "$ANDROID_HOME/build-tools"' not in text
        assert 'ls -d "$ANDROID_HOME"/build-tools' not in text
    assert 'android-native-symbols.py "$GITHUB_WORKSPACE/dist" --readelf "$MENRVA_ANDROID_READELF"' in release
    assert 'android-release-verify.py "$GITHUB_WORKSPACE/dist" "$MENRVA_ANDROID_BUILD_TOOLS/aapt2"' in release
    assert 'apksigner="$MENRVA_ANDROID_BUILD_TOOLS/apksigner"' in release
    print(f"Android tool preflight: {cases} offline SDK/NDK cases and both real Gradle entry blocks passed (stub Gradle only).")


if __name__ == "__main__":
    main()
