#!/usr/bin/env python3
"""Bind the six verified standalone APK signers to the selected release certificate.

The selected key's public certificate is read before assembly. No private key
is exported, and the verification step receives no signing password.
"""
import hashlib
import os
from pathlib import Path
import re
import runpy
import stat
import subprocess
import sys


NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]{0,127}", re.ASCII)
DIGEST = re.compile(r"[0-9a-f]{64}", re.ASCII)
DEBUG_CN = re.compile(r"(?:^|,\s*)CN=Android Debug(?:,|$)")
SIGNING_INPUTS = {
    "KEYSTORE_BASE64", "PROCRAFT_KEYSTORE", "PROCRAFT_KEYSTORE_PASSWORD",
    "PROCRAFT_KEY_ALIAS", "PROCRAFT_KEY_PASSWORD",
}


def certificate_fingerprint(keytool, keystore, environment):
    alias = environment.get("PROCRAFT_KEY_ALIAS", "")
    if not alias or not environment.get("PROCRAFT_KEYSTORE_PASSWORD"):
        raise ValueError("Missing selected Android signing alias or keystore password")
    if not stat.S_ISREG(keystore.lstat().st_mode) or keystore.stat().st_size <= 0:
        raise ValueError("Selected Android signing keystore is not a nonempty regular file")
    child_env = dict(environment)
    for name in SIGNING_INPUTS - {"PROCRAFT_KEYSTORE_PASSWORD"}:
        child_env.pop(name, None)
    # JDK keytool defaults to binary DER and returns the leaf certificate
    # of a key entry. apksigner fingerprints the same X.509 encoded bytes.
    # Do not print child errors/arguments that could name the selected alias.
    try:
        result = subprocess.run(
            [str(keytool), "-exportcert", "-keystore", str(keystore), "-alias", alias,
             "-storepass:env", "PROCRAFT_KEYSTORE_PASSWORD"],
            env=child_env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, check=True, timeout=30,
        )
    except (OSError, subprocess.SubprocessError):
        raise ValueError("Could not export the selected Android signing certificate") from None
    if not result.stdout:
        raise ValueError("Selected Android signing certificate export was empty")
    return hashlib.sha256(result.stdout).hexdigest()


def signer_identity(output):
    lines = output.splitlines()
    if (lines.count("Verifies") != 1 or "DOES NOT VERIFY" in lines
            or [line for line in lines if line.startswith("Number of signers:")] != ["Number of signers: 1"]):
        raise ValueError("Expected one successfully verified APK signer")
    # Exclude Source Stamp Signer and public-key fingerprints. The current
    # Gradle configuration uses a single ordinary key, not a rotation
    # lineage: reject missing, duplicate or differently labelled signers.
    digests = [line for line in lines if line.startswith("Signer ") and " certificate SHA-256 digest:" in line]
    subjects = [line for line in lines if line.startswith("Signer ") and " certificate DN:" in line]
    match = (re.fullmatch(r"Signer #1 certificate SHA-256 digest: ([0-9a-fA-F]{64})", digests[0])
             if len(digests) == 1 else None)
    prefix = "Signer #1 certificate DN: "
    if (match is None or len(subjects) != 1 or not subjects[0].startswith(prefix)
            or not subjects[0][len(prefix):]):
        raise ValueError("Missing, ambiguous or unsupported APK signer certificate evidence")
    return match[1].lower(), subjects[0][len(prefix):]


def verify_apks(dist, apksigner, version, mini, environment):
    mode = environment.get("MENRVA_ANDROID_SIGNING_MODE")
    expected = environment.get("MENRVA_ANDROID_SIGNER_SHA256", "")
    tagged = (environment.get("GITHUB_EVENT_NAME") == "push"
              and environment.get("GITHUB_REF_TYPE") == "tag")
    if (mode not in ("release", "debug") or (tagged and mode != "release")
            or (mode == "release" and not DIGEST.fullmatch(expected))
            or (mode == "debug" and (expected != "" or environment.get("GITHUB_EVENT_NAME") != "workflow_dispatch"))):
        raise ValueError("Missing or invalid selected Android signing receipt")
    if not NAME.fullmatch(version) or not NAME.fullmatch(mini):
        raise ValueError("Invalid selected Android release version")
    # Share the ABI filenames with the existing manifest/core admission.
    abis = runpy.run_path(str(Path(__file__).with_name("android-release-verify.py")))["ABIS"]
    names = {f"menrva-{edition}-android-{suffix}.apk"
             for _, suffix, _ in abis for edition in (version, "mini-" + mini)}
    files = {p.name: p for p in dist.glob("*.apk")}
    if set(files) != names or len(names) != 6:
        raise ValueError("Expected exactly the six selected Full/Mini APKs")
    for path in files.values():
        info = path.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_size <= 0:
            raise ValueError(f"{path.name}: APK is not a nonempty regular file")

    child_env = {name: value for name, value in environment.items() if name not in SIGNING_INPUTS}
    receipts = []
    shared = None
    for name, apk in sorted(files.items()):
        try:
            result = subprocess.run(
                [str(apksigner), "verify", "--verbose", "--print-certs", str(apk)],
                env=child_env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                text=True, check=True, timeout=300,
            )
            digest, subject = signer_identity(result.stdout)
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            raise ValueError(f"{name}: APK signing verification failed: {error}") from error
        debug = DEBUG_CN.search(subject) is not None
        if mode == "release":
            if "CN=Android Debug" in subject or digest != expected:
                raise ValueError(f"{name}: signer does not match the selected non-debug release certificate")
        elif not debug or (shared is not None and digest != shared):
            raise ValueError(f"{name}: expected the same Android Debug signer for all dry-run APKs")
        shared = digest
        receipts.append((name, digest))

    # Publish the receipt only after all six files match.
    description = "selected release certificate" if mode == "release" else "manual dry-run debug certificate"
    print(f"Verified all six APKs with the {description}: SHA-256 {shared}")
    for name, digest in receipts:
        print(f"    {name}")
        print(f"      Signer certificate SHA-256 digest: {digest}")


def main():
    args = sys.argv[1:]
    if len(args) == 3 and args[0] == "certificate":
        print(certificate_fingerprint(Path(args[1]), Path(args[2]), os.environ))
    elif len(args) == 5 and args[0] == "verify":
        verify_apks(Path(args[1]), Path(args[2]), args[3], args[4], os.environ)
    else:
        raise ValueError("usage: android-signing-verify.py certificate KEYTOOL KEYSTORE | verify DIST APKSIGNER VERSION MINI_VERSION")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from None
