#!/usr/bin/env python3
"""Offline actual release key/signature workflow blocks with synthetic inputs."""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parent.parent
RELEASE = (ROOT / ".github/workflows/release.yml").read_text()
VERSION = "1.2.3-beta.2"
MINI = "0.2.3"
ARCHES = ("arm64", "legacy-armeabi-v7a", "x86_64")
NAMES = sorted(f"menrva-{edition}-android-{arch}.apk"
               for edition in (VERSION, "mini-" + MINI) for arch in ARCHES)
CERTIFICATE = b"synthetic public certificate bytes, selected alias A"
OTHER_CERTIFICATE = b"synthetic public certificate bytes, selected alias B"
SIGNER = hashlib.sha256(CERTIFICATE).hexdigest()
OTHER_SIGNER = hashlib.sha256(OTHER_CERTIFICATE).hexdigest()
DEBUG_SIGNER = "d" * 64
KEYSTORE = b"synthetic keystore fixture; no keys"
KEYSTORE_BASE64 = base64.b64encode(KEYSTORE).decode()
PASSWORD = "fixture-password-not-a-real-secret"
ALIAS = "fixture selected alias"
DN = "CN=Menrva fixture,O=Example"
DEBUG_DN = "CN=Android Debug, O=Android, C=US"


def run_block(step):
    marker = f"      - name: {step}\n"
    assert RELEASE.count(marker) == 1
    start = RELEASE.index("        run: |\n", RELEASE.index(marker)) + len("        run: |\n")
    lines = []
    for line in RELEASE[start:].splitlines():
        if not line.strip():
            lines.append("")
        elif line.startswith("          "):
            lines.append(line[10:])
        else:
            break
    return "\n".join(lines) + "\n"


KEY_BLOCK = run_block("Release key")
APK_BLOCK = run_block("APK")


KEYTOOL = r'''#!/usr/bin/env python3
import base64
import os
from pathlib import Path
import sys
args = sys.argv[1:]
expected = ["-exportcert", "-keystore", str(Path(os.environ["RUNNER_TEMP"])/"release.p12"),
            "-alias", os.environ["MOCK_ALIAS"], "-storepass:env", "PROCRAFT_KEYSTORE_PASSWORD"]
assert args == expected, args
assert os.environ["PROCRAFT_KEYSTORE_PASSWORD"] == os.environ["MOCK_PASSWORD"]
assert all(name not in os.environ for name in ("KEYSTORE_BASE64", "PROCRAFT_KEYSTORE",
                                                "PROCRAFT_KEY_ALIAS", "PROCRAFT_KEY_PASSWORD"))
assert Path(args[2]).read_bytes() == base64.b64decode(os.environ["MOCK_KEYSTORE"])
marker = Path(os.environ["MOCK_KEYTOOL_MARKER"])
marker.write_text("public certificate export\n")
if os.environ["MOCK_KEYTOOL"] == "fail":
    # Even a tool failure must not forward credentials or alias to logs.
    print(os.environ["MOCK_PASSWORD"] + " " + os.environ["MOCK_ALIAS"], file=sys.stderr)
    sys.exit(19)
if os.environ["MOCK_KEYTOOL"] != "empty":
    sys.stdout.buffer.write(bytes.fromhex(os.environ["MOCK_CERTIFICATE"]))
'''

APKSIGNER = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys
args = sys.argv[1:]
assert args[:3] == ["verify", "--verbose", "--print-certs"] and len(args) == 4, args
assert all(name not in os.environ for name in ("KEYSTORE_BASE64", "PROCRAFT_KEYSTORE",
                    "PROCRAFT_KEYSTORE_PASSWORD", "PROCRAFT_KEY_ALIAS", "PROCRAFT_KEY_PASSWORD"))
apk = Path(args[3])
assert apk.parent == Path(os.environ["GITHUB_WORKSPACE"])/"dist"
assert apk.read_bytes()
with Path(os.environ["MOCK_APKSIGNER_MARKER"]).open("a") as marker:
    marker.write(apk.name + "\n")
report = json.loads(Path(os.environ["MOCK_REPORTS"]).read_text())[apk.name]
sys.stdout.write(report["output"])
sys.exit(report.get("status", 0))
'''


def cert_report(digest=SIGNER, subject=DN, count=1, signer="Signer #1"):
    return (f"Verifies\nVerified using v1 scheme (JAR signing): true\n"
            f"Verified using v2 scheme (APK Signature Scheme v2): true\n"
            f"Number of signers: {count}\n{signer} certificate DN: {subject}\n"
            f"{signer} certificate SHA-256 digest: {digest}\n"
            f"{signer} public key SHA-256 digest: {'f' * 64}\n")


def executable(path, script):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(script)
    path.chmod(0o755)


class Fixture:
    def __init__(self, base):
        self.base = base
        self.root = base / "checkout"
        (self.root / "packaging").mkdir(parents=True)
        for name in ("android-signing-verify.py", "android-release-verify.py"):
            shutil.copyfile(ROOT / "packaging" / name, self.root / "packaging" / name)
        self.runner = base / "runner temp"
        self.runner.mkdir()
        self.envfile = base / "GITHUB_ENV"
        self.envfile.write_text("EXISTING=unchanged\n")
        self.summary = base / "summary"
        self.summary.write_bytes(b"previous summary\n")
        self.key_marker = base / "keytool-called"
        self.apk_marker = base / "apksigner-called"
        self.reports = base / "reports.json"
        java = base / "selected Java"
        tools = base / "selected build tools"
        self.keytool = java / "bin/keytool"
        executable(self.keytool, KEYTOOL)
        executable(tools / "apksigner", APKSIGNER)
        self.env = {
            "PATH": os.defpath, "GITHUB_WORKSPACE": str(self.root),
            "RUNNER_TEMP": str(self.runner), "GITHUB_ENV": str(self.envfile),
            "GITHUB_STEP_SUMMARY": str(self.summary), "JAVA_HOME": str(java),
            "MENRVA_ANDROID_BUILD_TOOLS": str(tools), "VERSION": VERSION,
            "MINI_VERSION": MINI, "GITHUB_EVENT_NAME": "push", "GITHUB_REF_TYPE": "tag",
            "KEYSTORE_BASE64": KEYSTORE_BASE64, "PROCRAFT_KEYSTORE_PASSWORD": PASSWORD,
            "PROCRAFT_KEY_ALIAS": ALIAS, "PROCRAFT_KEY_PASSWORD": "synthetic-unused-keypass",
            "MOCK_KEYSTORE": KEYSTORE_BASE64, "MOCK_PASSWORD": PASSWORD, "MOCK_ALIAS": ALIAS,
            "MOCK_CERTIFICATE": CERTIFICATE.hex(), "MOCK_KEYTOOL": "ok",
            "MOCK_KEYTOOL_MARKER": str(self.key_marker),
            "MOCK_APKSIGNER_MARKER": str(self.apk_marker), "MOCK_REPORTS": str(self.reports),
        }
        self.dist = self.root / "dist"
        self.dist.mkdir()
        for name in NAMES:
            with zipfile.ZipFile(self.dist / name, "w") as apk:
                apk.writestr("fixture/identity", name)

    def release_key(self, *, mode=None, digest="", expect_call=False, changes=None):
        env = dict(self.env, **(changes or {}))
        result = subprocess.run(["bash", "-e", "-c", KEY_BLOCK], cwd=self.root, env=env,
                                capture_output=True, text=True, timeout=10)
        assert PASSWORD not in result.stdout + result.stderr
        assert ALIAS not in result.stdout + result.stderr
        assert KEYSTORE_BASE64 not in result.stdout + result.stderr
        assert self.key_marker.exists() == expect_call, (result.stdout, result.stderr)
        receipt = dict(line.split("=", 1) for line in self.envfile.read_text().splitlines())
        if mode is None:
            assert result.returncode != 0 and receipt == {"EXISTING": "unchanged"}, result
        else:
            expected = {"EXISTING": "unchanged", "MENRVA_ANDROID_SIGNING_MODE": mode,
                        "MENRVA_ANDROID_SIGNER_SHA256": digest}
            if mode == "release":
                path = self.runner / "release.p12"
                expected["PROCRAFT_KEYSTORE"] = str(path)
                assert path.read_bytes() == KEYSTORE
                assert path.stat().st_mode & 0o777 == 0o600
            else:
                assert not (self.runner / "release.p12").exists()
            assert result.returncode == 0 and receipt == expected, (receipt, result)
            self.env.update(receipt)

    def verify(self, *, want=False, expected_calls=None, digest=SIGNER, report=None, changes=None):
        reports = {name: {"output": cert_report(digest)} for name in NAMES}
        if report:
            reports.update(report)
        self.reports.write_text(json.dumps(reports))
        env = dict(self.env, **(changes or {}))
        before = self.summary.read_bytes()
        result = subprocess.run(["bash", "-e", "-c", APK_BLOCK], cwd=self.root, env=env,
                                capture_output=True, text=True, timeout=30)
        calls = self.apk_marker.read_text().splitlines() if self.apk_marker.exists() else []
        if expected_calls is not None:
            assert calls == expected_calls, (calls, result)
        assert (result.returncode == 0) == want, (result.stdout, result.stderr, calls)
        if want:
            assert calls == NAMES
            summary = self.summary.read_bytes()
            assert summary.startswith(before) and f"SHA-256 {digest}".encode() in summary
            assert all(name.encode() in summary for name in NAMES)
            assert summary.count(b"Signer certificate SHA-256 digest:") == 6
            assert DN.encode() not in summary and DEBUG_DN.encode() not in summary
        else:
            assert self.summary.read_bytes() == before
        assert PASSWORD not in result.stdout + result.stderr
        assert ALIAS not in result.stdout + result.stderr


def main():
    with tempfile.TemporaryDirectory(prefix="menrva-android-signing-") as td:
        base = Path(td)
        cases = 0

        def fixture(label):
            nonlocal cases
            cases += 1
            return Fixture(base / f"{cases}-{label}")

        f = fixture("tagged-release")
        f.release_key(mode="release", digest=SIGNER, expect_call=True)
        f.verify(want=True)
        f = fixture("manual-selected-other")
        manual = {"GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REF_TYPE": "branch"}
        f.release_key(mode="release", digest=OTHER_SIGNER, expect_call=True,
                      changes=dict(manual, MOCK_CERTIFICATE=OTHER_CERTIFICATE.hex()))
        f.verify(want=True, digest=OTHER_SIGNER, changes=manual)
        f = fixture("manual-debug")
        f.release_key(mode="debug", changes=dict(manual, KEYSTORE_BASE64=""))
        f.verify(want=True, digest=DEBUG_SIGNER, changes=manual,
                 report={name: {"output": cert_report(DEBUG_SIGNER, DEBUG_DN)} for name in NAMES})

        for label, changes, called in (
            ("missing-tag-key", {"KEYSTORE_BASE64": ""}, False),
            ("invalid-base64", {"KEYSTORE_BASE64": "not base64!"}, False),
            ("missing-alias", {"PROCRAFT_KEY_ALIAS": ""}, False),
            ("missing-password", {"PROCRAFT_KEYSTORE_PASSWORD": ""}, False),
            ("keytool-failure", {"MOCK_KEYTOOL": "fail"}, True),
            ("empty-certificate", {"MOCK_KEYTOOL": "empty"}, True),
        ):
            f = fixture(label)
            f.release_key(changes=changes, expect_call=called)
        f = fixture("keytool-missing")
        f.keytool.unlink()
        f.release_key()

        # Exact selected public certificate is independent of reported DN,
        # and only ordinary signer #1 (not a source stamp or public key)
        # can supply it. A refusal never writes a successful summary.
        selected = {"MENRVA_ANDROID_SIGNING_MODE": "release", "MENRVA_ANDROID_SIGNER_SHA256": SIGNER}
        valid = cert_report()
        failures = (
            ("wrong-nondebug-cert", cert_report(OTHER_SIGNER), 0),
            ("matching-dn-wrong-digest", cert_report(OTHER_SIGNER, DN), 0),
            ("wrong-cert-correct-stamp", cert_report(OTHER_SIGNER)
             + f"Source Stamp Signer certificate SHA-256 digest: {SIGNER}\n", 0),
            ("wrong-cert-correct-public-key", cert_report(OTHER_SIGNER).replace("f" * 64, SIGNER), 0),
            ("debug-even-selected-cert", cert_report(SIGNER, DEBUG_DN), 0),
            ("multiple-signers", cert_report(count=2), 0),
            ("duplicate-digest", valid + f"Signer #1 certificate SHA-256 digest: {SIGNER}\n", 0),
            ("duplicate-dn", valid + f"Signer #1 certificate DN: {DN}\n", 0),
            ("different-signer-index", cert_report(signer="Signer #2"), 0),
            ("rotation-label", cert_report(signer="Signer (minSdkVersion=33, maxSdkVersion=99)"), 0),
            ("malformed-digest", cert_report(SIGNER[:-1]), 0),
            ("empty-subject", cert_report(subject=""), 0),
            ("missing-number-of-signers", valid.replace("Number of signers: 1\n", ""), 0),
            ("missing-verifies", valid.replace("Verifies\n", ""), 0),
            ("missing-digest", valid.replace(f"Signer #1 certificate SHA-256 digest: {SIGNER}\n", ""), 0),
            ("only-stamp", valid.replace("Signer #1", "Source Stamp Signer"), 0),
            ("verifier-failure-despite-output", valid, 17),
            ("verification-denied", valid + "DOES NOT VERIFY\n", 0),
        )
        for label, output, status in failures:
            f = fixture(label)
            f.verify(changes=selected, report={NAMES[-1]: {"output": output, "status": status}},
                     expected_calls=NAMES)
        f = fixture("all-wrong-certs")
        f.verify(changes=selected, digest=OTHER_SIGNER, expected_calls=NAMES[:1])

        debug = dict(manual, MENRVA_ANDROID_SIGNING_MODE="debug", MENRVA_ANDROID_SIGNER_SHA256="")
        for label, report in (
            ("manual-debug-mixed", cert_report("e" * 64, DEBUG_DN)),
            ("manual-debug-nondebug", cert_report(DEBUG_SIGNER, DN)),
        ):
            f = fixture(label)
            reports = {name: {"output": cert_report(DEBUG_SIGNER, DEBUG_DN)} for name in NAMES}
            reports[NAMES[-1]] = {"output": report}
            f.verify(changes=debug, report=reports, expected_calls=NAMES)
        for label, changes in (
            ("unprepared-mode", {}),
            ("missing-release-digest", {"MENRVA_ANDROID_SIGNING_MODE": "release"}),
            ("malformed-release-digest", dict(selected, MENRVA_ANDROID_SIGNER_SHA256="foreign")),
            ("tagged-debug-receipt", {"MENRVA_ANDROID_SIGNING_MODE": "debug",
                                      "MENRVA_ANDROID_SIGNER_SHA256": ""}),
            ("debug-with-release-digest", dict(debug, MENRVA_ANDROID_SIGNER_SHA256=SIGNER)),
            ("not-a-manual-dry-run", dict(debug, GITHUB_EVENT_NAME="other")),
        ):
            f = fixture(label)
            f.verify(changes=changes, expected_calls=[])

        for label in ("missing", "extra", "empty", "symlink", "directory"):
            f = fixture("apk-" + label)
            path = f.dist / NAMES[0]
            if label == "extra":
                (f.dist / "other.apk").write_bytes(b"foreign")
            elif label == "empty":
                path.write_bytes(b"")
            else:
                path.unlink()
                if label == "symlink":
                    path.symlink_to(f.dist / NAMES[1])
                elif label == "directory":
                    path.mkdir()
            f.verify(changes=selected, expected_calls=[])
        # Certificate verification must remain after every prior release gate
        # and before upload; the ordinary CI path never assembles or signs APKs.
        assert RELEASE.index("      - name: Release key\n") < RELEASE.index("      - name: Build\n")
        assert RELEASE.index("      - name: Verify actual ELF LOAD and APK page alignment\n") < RELEASE.index("      - name: APK\n")
        assert RELEASE.index("      - name: APK\n") < RELEASE.index("          name: release-apk\n")
        print(f"Android signing identity: {cases} isolated actual release workflow cases; "
              "selected certificate, six signer checks and dry-run policy (no real signing).")


if __name__ == "__main__":
    main()
