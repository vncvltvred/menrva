#!/usr/bin/env python3
"""Offline mobile CI/release separation, including the actual iPad compile script."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github/workflows"
IPAD = (WORKFLOWS / "ipad.yml").read_text()
MINI = (WORKFLOWS / "mini.yml").read_text()
CI = (WORKFLOWS / "ci.yml").read_text()
RELEASE = (WORKFLOWS / "release.yml").read_text()


def workflow_call(name):
    command = "run: bash ios/check-ipad-build.sh " + name
    assert IPAD.count(command) == 1
    # GitHub runner context is available in steps.env, not jobs.<job_id>.env.
    step_env = "        env:\n          IPAD_CI_DERIVED: ${{ runner.temp }}/menrva-ipad-device\n"
    assert IPAD.count(step_env + "        " + command) == 1
    return command[len("run: "):].split()


APP = workflow_call("app")
WIDGET = workflow_call("widget")
for workflow in (IPAD, MINI, CI):
    assert "ios/build-ipa.sh" not in workflow and "ios/sign-ipa.sh" not in workflow
    assert "assembleFullRelease" not in workflow and "assembleMiniRelease" not in workflow
    assert "ipados-work-in-progress" not in workflow and "dist-widget" not in workflow
assert IPAD.count("IPAD_CI_DERIVED: ${{ runner.temp }}/menrva-ipad-device") == 2
assert "    env:\n      IPAD_CI_DERIVED:" not in IPAD
assert "name: Plugin filters on Metal" in IPAD and "name: iPad screens (simulator)" in IPAD
assert "xcrun simctl install" in IPAD and "name: ipad-screens" in IPAD
assert "bash ios/test-mini.sh" in MINI and "MenrvaMini.xcresult" in MINI
assert ":mini-ui:testDebugUnitTest --rerun" in CI
assert "-Pprocraft.mini=true" in CI
assert "android-ci-unit-receipts.py --not-before-ns" in CI
settings = (ROOT / "android/settings.gradle.kts").read_text()
assert settings.count('if (providers.gradleProperty("procraft.mini").orElse(providers.gradleProperty("procraft.pocket")).orNull == "true")') == 2
assert 'listOf("mini-core" to "core", "mini-ui" to "ui")' in settings
assert ":mini-ui:testDebugUnitTest" not in RELEASE
assert "android-ci-unit-receipts.py" not in RELEASE
assert RELEASE.count("  ipados:\n") == 1
for command in ("bash ios/build-ipa.sh --edition ipad", "bash ios/build-ipa.sh --edition mini",
                "bash ios/sign-ipa.sh --edition ipad", "bash ios/sign-ipa.sh --edition mini",
                ":app:assembleFullRelease :app:assembleMiniRelease",
                "android-release-verify.py", "android-native-symbols.py",
                "android-elf-alignment.py", "android-signing-verify.py verify"):
    assert command in RELEASE, command


def executable(path, script):
    path.write_text(script)
    path.chmod(0o755)


class Fixture:
    def __init__(self, root):
        self.root = root
        self.derived = root / "derived output"
        self.app = self.derived / "Build/Products/Release-iphoneos/Menrva.app"
        self.widget = self.app / "PlugIns/RecentWidget.appex"
        self.log = root / "calls"
        self.bin = root / "bin"
        for folder in (self.bin, root / "ios", root / "android", root / "tmp"):
            folder.mkdir(parents=True, exist_ok=True)
        for file in ("ios/check-ipad-build.sh", "ios/release-edition.sh", "android/gradle.properties",
                     "packaging/release-name.sh"):
            (root / file).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / file, root / file)
        props = dict(line.split("=", 1) for line in (root / "android/gradle.properties").read_text().splitlines()
                     if line and not line.startswith("#") and "=" in line)
        self.env = {
            "PATH": str(self.bin) + os.pathsep + os.defpath,
            "HOME": str(root), "TMPDIR": str(root / "tmp"),
            "IPAD_CI_DERIVED": str(self.derived), "MOCK_CALLS": str(self.log),
            "MOCK_VERSION": props["procraft.version"], "MOCK_BUILD": props["procraft.versionCode"],
            "MOCK_FAILURE": "none",
        }

        executable(root / "ios/build-rust.sh", """#!/usr/bin/env bash
set -eu
[[ $# == 1 && "$1" == iphoneos && "$PROCRAFT_APP_VERSION" == "$MOCK_VERSION" ]]
printf 'core %s\\n' "$PROCRAFT_WIDGET" >>"$MOCK_CALLS"
""")
        executable(self.bin / "xcodegen", """#!/usr/bin/env bash
set -eu
[[ $# == 3 && "$1" == generate && "$2" == --spec && "$3" == project.yml ]]
[[ "${PWD##*/}" == ios ]]
printf 'xcodegen %s\\n' "$PROCRAFT_WIDGET" >>"$MOCK_CALLS"
""")
        executable(self.bin / "xcodebuild", """#!/usr/bin/env python3
import os
from pathlib import Path
import sys
derived = Path(os.environ["IPAD_CI_DERIVED"])
version = os.environ["MOCK_VERSION"]
build = os.environ["MOCK_BUILD"]
widget = os.environ["PROCRAFT_WIDGET"]
assert sys.argv[1:] == [
    "-project", "ios/Menrva.xcodeproj", "-scheme", "Menrva", "-configuration", "Release",
    "-sdk", "iphoneos", "-destination", "generic/platform=iOS", "-derivedDataPath", str(derived),
    "build", "ARCHS=arm64", "CODE_SIGNING_ALLOWED=NO", "CODE_SIGNING_REQUIRED=NO",
    "CODE_SIGN_IDENTITY=", "MARKETING_VERSION=" + version.split("-")[0],
    "CURRENT_PROJECT_VERSION=" + build, "PROCRAFT_NIGHTLY=" + (version if "-" in version else ""),
], sys.argv
with Path(os.environ["MOCK_CALLS"]).open("a") as log:
    log.write("xcodebuild " + widget + "\\n")
failure = os.environ["MOCK_FAILURE"]
if failure == "xcodebuild":
    raise SystemExit(23)
app = derived / "Build/Products/Release-iphoneos/Menrva.app"
app.mkdir(parents=True, exist_ok=True)
if failure != "missing-app":
    (app / "Menrva").write_bytes(b"compile fixture")
if (widget == "YES" and failure != "missing-widget") or failure == "unexpected-widget":
    appex = app / "PlugIns/RecentWidget.appex"
    appex.mkdir(parents=True, exist_ok=True)
    (appex / "RecentWidget").write_bytes(b"widget fixture")
""")

    def calls(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def run(self, command, *, success, failure="none", env=None, no_calls=False):
        before = self.calls()
        result = subprocess.run(command, cwd=self.root,
                                env=dict(self.env, MOCK_FAILURE=failure, **(env or {})),
                                capture_output=True, text=True, timeout=15)
        assert (result.returncode == 0) == success, (command, result.stdout, result.stderr)
        if success:
            assert "no distributable package created" in result.stdout
        else:
            assert "compile passed" not in result.stdout
        if no_calls:
            assert self.calls() == before, self.calls()
        assert not list(self.root.rglob("*.ipa")) and not list(self.root.rglob("*.xcarchive"))
        assert not (self.root / "dist").exists()
        return result


with tempfile.TemporaryDirectory(prefix="menrva-mobile-ci-split-") as temporary:
    root = Path(temporary)
    f = Fixture(root / "both")
    f.run(APP, success=True)
    assert (f.app / "Menrva").is_file() and not f.widget.exists()
    f.run(WIDGET, success=True)
    assert (f.widget / "RecentWidget").is_file()
    assert f.calls() == ["core NO", "xcodegen NO", "xcodebuild NO",
                         "core YES", "xcodegen YES", "xcodebuild YES"]
    f.run(APP, success=False, no_calls=True)
    f.run(WIDGET, success=False, no_calls=True)

    f = Fixture(root / "wrong-build")
    wrong = f.run(APP, success=False, env={"VERSION": "1.2.3", "BUILD": "101"}, no_calls=True)
    assert "disagrees with the canonical release resolver" in wrong.stderr
    invalid = f.run(APP, success=False, env={"VERSION": "1.2.3-nightly.20270229.1", "BUILD": "1020399"},
                    no_calls=True)
    assert "Gregorian" in invalid.stderr

    f = Fixture(root / "widget-first")
    f.run(WIDGET, success=False, no_calls=True)
    for failure in ("xcodebuild", "missing-app", "unexpected-widget"):
        f = Fixture(root / failure)
        f.run(APP, success=False, failure=failure)
    for failure in ("xcodebuild", "missing-widget"):
        f = Fixture(root / ("widget-" + failure))
        f.run(APP, success=True)
        f.run(WIDGET, success=False, failure=failure)

    f = Fixture(root / "stale-output")
    f.derived.mkdir()
    sentinel = f.derived / "foreign"
    sentinel.write_bytes(b"leave existing data alone")
    f.run(APP, success=False, no_calls=True)
    assert sentinel.read_bytes() == b"leave existing data alone"

    f = Fixture(root / "invalid-arguments")
    f.run(APP + ["unexpected"], success=False, no_calls=True)
    f.run(APP[:-1] + ["unknown"], success=False, no_calls=True)
    f.run(APP, success=False, env={"IPAD_CI_DERIVED": "relative"}, no_calls=True)
print("Mobile CI split: actual iPad script positive, order, failure and stale-output gates; "
      "release-only APK/IPA owners and simulator checks retained (stub Apple tools only).")
