#!/usr/bin/env python3
"""Verify immutable run artifact archives before extracting exact release assets.

GitHub REST run/id/digest custody is bound to the exact producer job output.
Successful jobs reused by a partial rerun retain their prior artifact receipt;
a failed optional producer with no receipt cannot silently use an old name.
This does not attest the compiler or provide an external build signature.
"""
import hashlib
import io
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile


def require(ok, message):
    if not ok:
        raise ValueError(message)


RECEIPT_KEYS = {
    "release-apk": "APK",
    "release-desktop-windows-x64": "WINDOWS_X64",
    "release-desktop-linux-x86_64": "LINUX_X64",
    "release-desktop-windows-arm64": "WINDOWS_ARM64",
    "release-desktop-linux-aarch64": "LINUX_AARCH64",
    "release-desktop-macos-universal": "MACOS",
    "release-ipados": "IPADOS",
    "release-iphone-mini": "IPHONE_MINI",
}


def producer_receipts(environment, expected, required):
    receipts = {}
    for name, key in RECEIPT_KEYS.items():
        ident = environment.get(f"MENRVA_{key}_ID", "")
        digest = environment.get(f"MENRVA_{key}_DIGEST", "")
        if not ident and not digest:
            require(name not in required, f"missing required producer output {name}")
            continue
        require(name in expected and re.fullmatch(r"[1-9][0-9]*", ident)
                and re.fullmatch(r"[0-9a-f]{64}", digest), f"invalid producer output {name}")
        receipts[name] = (int(ident), "sha256:" + digest)
    require(len({v[0] for v in receipts.values()}) == len(receipts), "reused producer output ID")
    return receipts


def select_artifacts(pages, expected, required, run_id, sha, repository_id, receipts=None):
    require(isinstance(pages, list) and pages, "missing workflow artifact pages")
    records = []
    for page in pages:
        require(isinstance(page, dict) and isinstance(page.get("artifacts"), list)
                and type(page.get("total_count")) is int, "malformed workflow artifact page")
        records.extend(page["artifacts"])
    require(all(page["total_count"] == len(records) for page in pages),
            "workflow artifact inventory changed or is incomplete")
    ids, selected = set(), {}
    for item in records:
        require(isinstance(item, dict) and type(item.get("id")) is int and item["id"] > 0
                and item["id"] not in ids and isinstance(item.get("name"), str),
                "duplicate or malformed workflow artifact ID")
        ids.add(item["id"])
        name = item["name"]
        if not name.startswith("release-"):
            continue
        require(name in expected, f"unexpected artifact {name}")
        if receipts is not None:
            # A prior attempt can still appear in the run inventory. Select
            # only the explicitly receipted numeric ID, never by name/order;
            # absence of that ID still refuses at the final membership check.
            receipt = receipts.get(name)
            if receipt is None or item["id"] != receipt[0]:
                continue
            require(item.get("digest") == receipt[1],
                    f"artifact does not match exact producer output {name}")
        require(name not in selected, f"duplicate artifact {name}")
        run = item.get("workflow_run")
        require(isinstance(run, dict) and run.get("id") == run_id
                and type(run.get("id")) is int
                and run.get("head_sha") == sha and run.get("repository_id") == repository_id
                and type(run.get("repository_id")) is int,
                f"wrong workflow run, source or repository for {name}")
        digest = item.get("digest")
        require(isinstance(digest, str) and re.fullmatch(r"sha256:[0-9a-f]{64}", digest),
                f"missing or invalid immutable archive digest for {name}")
        length = item.get("size_in_bytes")
        require(item.get("expired") is False and type(length) is int and length > 0,
                f"expired or invalid archive length for {name}")
        selected[name] = item
    require(required <= selected.keys(), f"missing required artifacts {sorted(required-selected.keys())}")
    if receipts is not None:
        require(selected.keys() == receipts.keys(), "a verified producer output has no matching artifact")
    return selected


def gh_environment():
    # https://cli.github.com/manual/gh_help_environment
    # HTTP diagnostics can disclose signed archive redirect URLs.
    return {key: value for key, value in os.environ.items() if key not in ("GH_DEBUG", "DEBUG")}


def gh_download(repository, item, target):
    # Construct the authenticated API endpoint from the trusted run and numeric
    # artifact ID, not an arbitrary URL returned in metadata. GH follows the
    # documented archive redirect; do not log the signed temporary URL.
    endpoint = f"repos/{repository}/actions/artifacts/{item['id']}/zip"
    # Do not echo the download client's stderr: a failed redirect may include
    # the signed URL even with debug disabled. The qualification error below
    # identifies the failed archive without exposing the redirect.
    with subprocess.Popen(["gh", "api", "--method", "GET", endpoint], stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, env=gh_environment()) as child:
        try:
            remaining = item["size_in_bytes"]
            with target.open("xb") as handle:
                while True:
                    data = child.stdout.read(min(1024 * 1024, remaining + 1))
                    if not data:
                        break
                    require(len(data) <= remaining, "download exceeded reported archive size")
                    handle.write(data)
                    remaining -= len(data)
            require(child.wait() == 0 and remaining == 0, "incomplete archive download")
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()


def verify_extract(archive, item, expected_files, directory):
    require(archive.stat().st_size == item["size_in_bytes"], "downloaded archive length differs")
    digest = hashlib.sha256()
    with archive.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    require("sha256:" + digest.hexdigest() == item["digest"], "downloaded archive digest differs")
    with zipfile.ZipFile(archive) as bundle:
        members = bundle.infolist()
        names = [member.filename for member in members]
        require(len(names) == len(set(names)) and set(names) == expected_files,
                "archive members differ from exact producer inventory")
        # Names come only from the existing qualified producer inventory.
        # Reject link/special entries and any nested or invalid names. Check
        # managed runner free space before extraction rather than truncating.
        for member in members:
            require("/" not in member.filename and "\\" not in member.filename
                    and member.orig_filename == member.filename
                    and not member.is_dir() and not member.external_attr & 0x10
                    # GitHub release assets must each be under 2 GiB.
                    # https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases
                    and 0 < member.file_size < 2**31
                    and stat.S_IFMT(member.external_attr >> 16) in (0, stat.S_IFREG),
                    "archive contains an invalid or nonregular release asset")
        require(sum(member.file_size for member in members) <= shutil.disk_usage(directory.parent).free,
                "insufficient free space for release assets")
        directory.mkdir()
        for member in members:
            with bundle.open(member) as src, (directory / member.filename).open("xb") as dst:
                shutil.copyfileobj(src, dst, 1024 * 1024)
            require((directory / member.filename).stat().st_size == member.file_size,
                    "extracted release asset length differs")


def retrieve(pages, expected, required, run_id, sha, repository_id, repository, target, fetch=gh_download, receipts=None):
    require(not os.path.lexists(target), "release input directory already exists")
    selected = select_artifacts(pages, expected, required, run_id, sha, repository_id, receipts)
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="menrva-release-", dir=target.parent) as tmp:
        root = Path(tmp)
        stage = root / "verified"
        stage.mkdir()
        for name, item in sorted(selected.items()):
            archive = root / f"{item['id']}.zip"
            require(item["size_in_bytes"] <= shutil.disk_usage(root).free,
                    "insufficient free space to receive archive")
            fetch(repository, item, archive)
            verify_extract(archive, item, expected[name], stage / name)
            archive.unlink()
            print(f"Verified immutable artifact {item['id']}: {name}", flush=True)
        stage.rename(target)


def self_test():
    import copy
    expected = {"release-apk": {"a.apk"}, "release-desktop": {"b.zip"}, "release-mac": {"c.dmg"}}
    required = {"release-apk", "release-desktop"}
    sha = "1" * 40
    run_id, repository_id = 123, 456
    repository = "fixture/repo"

    def archive(names):
        out = io.BytesIO()
        with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_STORED) as z:
            for name, data in names:
                if isinstance(name, zipfile.ZipInfo):
                    z.writestr(name, data)
                else:
                    z.writestr(name, data)
        return out.getvalue()

    good = {"release-apk": archive([("a.apk", b"same length")]),
            "release-desktop": archive([("b.zip", b"desktop")]),
            "release-mac": archive([("c.dmg", b"apple")])}

    def metadata(name, data, index):
        return {"id": index, "name": name, "size_in_bytes": len(data), "expired": False,
                "digest": "sha256:" + hashlib.sha256(data).hexdigest(),
                "workflow_run": {"id": run_id, "head_sha": sha, "repository_id": repository_id}}

    def pages(records):
        return [{"total_count": len(records), "artifacts": records[:1]},
                {"total_count": len(records), "artifacts": records[1:]}]

    records = [metadata(name, data, i + 1) for i, (name, data) in enumerate(good.items())]
    with tempfile.TemporaryDirectory(prefix="menrva-download-fixture-") as tmp:
        base = Path(tmp)
        def attempt(label, items, payloads, accepted=False, page_override=None):
            target = base / label
            def fetch(repo, item, target):
                assert repo == repository
                target.write_bytes(payloads[item["name"]])
            try:
                retrieve(page_override if page_override is not None else pages(items),
                         expected, required, run_id, sha, repository_id, repository, target, fetch)
            except (ValueError, OSError, zipfile.BadZipFile):
                assert not accepted and not target.exists(), label
            else:
                assert accepted and target.exists(), label
                assert set(p.name for p in target.iterdir()) == {x["name"] for x in items if x["name"].startswith("release-")}
        attempt("all", records, good, True)
        attempt("optional-absent", records[:2], good, True)
        attempt("other-artifacts", records + [metadata("stock-quick-looks", b"ignored", 4)], good, True)
        attempt("required-missing", records[1:], good)
        attempt("duplicate-id", records + [metadata("unrelated", b"ignored", 1)], good)
        attempt("duplicate-producer", records + [metadata("release-apk", good["release-apk"], 4)], good)
        attempt("unknown-producer", records + [metadata("release-other", b"unexpected", 4)], good)
        attempt("incomplete-pages", records, good, page_override=[{"total_count": 99, "artifacts": records}])
        for key, value in (("expired", True), ("digest", None), ("size_in_bytes", 0)):
            bad = copy.deepcopy(records); bad[0][key] = value
            attempt(key, bad, good)
        for key, value in (("id", run_id+1), ("head_sha", "2"*40), ("repository_id", repository_id+1),
                           ("id", float(run_id)), ("repository_id", float(repository_id))):
            bad = copy.deepcopy(records); bad[0]["workflow_run"][key] = value
            attempt("wrong-"+key+"-"+type(value).__name__, bad, good)
        substituted = dict(good)
        substituted["release-apk"] = archive([("a.apk", b"fake length")])
        assert len(substituted["release-apk"]) == len(good["release-apk"])
        attempt("same-size-substitution", records, substituted)
        link = zipfile.ZipInfo("a.apk")
        link.external_attr = (stat.S_IFLNK | 0o777) << 16
        dos_dir = zipfile.ZipInfo("a.apk")
        dos_dir.create_system = 0
        dos_dir.external_attr = 0x10
        null_member = archive([("a.apk_suffix", b"x")]).replace(b"a.apk_suffix", b"a.apk\x00suffix")
        with zipfile.ZipFile(io.BytesIO(null_member)) as z:
            assert z.infolist()[0].filename == "a.apk"
            assert z.infolist()[0].orig_filename != "a.apk"
        # Change only the central directory's declared size, without allocating
        # a large payload. Admission must refuse before trying to read it.
        oversized = bytearray(archive([("a.apk", b"x")]))
        central = oversized.index(b"PK\x01\x02")
        oversized[central + 24:central + 28] = (2**31).to_bytes(4, "little")
        with zipfile.ZipFile(io.BytesIO(oversized)) as z:
            assert z.infolist()[0].file_size == 2**31
        for name, data in (("dos-directory", archive([(dos_dir, b"x")])),
                           ("null-truncated", null_member),
                           ("release-asset-too-large", bytes(oversized)),
                           ("wrong-member", archive([("a.zip", b"x")])),
                           ("extra-member", archive([("a.apk", b"x"), ("extra", b"y")])),
                           ("nested-member", archive([("../a.apk", b"x")])),
                           ("symlink-member", archive([(link, b"target")])),
                           ("empty-member", archive([("a.apk", b"")]))):
            altered = dict(good); altered["release-apk"] = data
            changed = [metadata("release-apk", data, 1)] + records[1:]
            attempt(name, changed, altered)
    print("Release archive custody: three valid and twenty-two refusal fixtures passed (synthetic archives).")

    # Execute the real CLI and binary subprocess path, not the injected fetch
    # adapter above. The gh mock admits only the exact expected endpoints.
    with tempfile.TemporaryDirectory(prefix="menrva-download-cli-") as tmp:
        root = Path(tmp)
        mock = root / "gh"
        mock.write_text("""#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
mode = os.environ["MOCK_MODE"]
if "GH_DEBUG" in os.environ or "DEBUG" in os.environ: sys.exit(95)
fixture = Path(os.environ["MOCK_ROOT"])
args = sys.argv[1:]
if args == ["api", "--method", "GET", "--paginate", "--slurp", "repos/fixture/repo/actions/runs/123/artifacts?per_page=100"]:
    if mode == "list-failed": sys.exit(90)
    sys.stdout.buffer.write((fixture / "pages.json").read_bytes()); sys.exit(0)
if len(args) == 4 and args[:3] == ["api", "--method", "GET"]:
    prefix = "repos/fixture/repo/actions/artifacts/"
    endpoint = args[3]
    if not endpoint.startswith(prefix) or not endpoint.endswith("/zip"): sys.exit(91)
    ident = endpoint[len(prefix):-4]
    if not ident.isdecimal(): sys.exit(92)
    data = (fixture / (ident + ".zip")).read_bytes()
    if ident == "1":
        if mode == "long": data += b"!"
        if mode == "short": data = data[:-1]
        if mode == "same-size": data = data[:-1] + bytes([data[-1] ^ 1])
    sys.stdout.buffer.write(data)
    if mode == "download-failed":
        sys.stderr.write("fixture signed redirect SECRET-URL\\n")
    sys.exit(93 if ident == "1" and mode == "download-failed" else 0)
sys.exit(94)
""")
        mock.chmod(0o755)
        inventory = runpy.run_path(str(Path(__file__).with_name("release-inventory.py")))
        v, mini = "1.2.3", "1.0.0"
        spec = inventory["inventory"](v, mini, inventory["REQUIRED"], set())
        rows = []
        for i, (name, names) in enumerate(sorted(spec.items()), 1):
            data = archive([(asset, asset.encode()) for asset in sorted(names)])
            (root / f"{i}.zip").write_bytes(data)
            rows.append(metadata(name, data, i))
        (root / "pages.json").write_text(json.dumps(pages(rows)))
        env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"],
                   GITHUB_REPOSITORY=repository, GITHUB_SHA=sha, GITHUB_RUN_ID=str(run_id),
                   GITHUB_REPOSITORY_ID=str(repository_id), VERSION=v, MINI_VERSION=mini,
                   RELEASE_ALLOW_LINUX_ARM="false", RELEASE_ALLOW_MACOS="false",
                   RELEASE_ALLOW_IPADOS="false", RELEASE_ALLOW_IPHONE_MINI="false",
                   PROCRAFT_APPIMAGE_PUBLIC_RELEASE="false", MOCK_ROOT=str(root), GH_DEBUG="api", DEBUG="1")
        for item in rows:
            key = RECEIPT_KEYS[item["name"]]
            env[f"MENRVA_{key}_ID"] = str(item["id"])
            env[f"MENRVA_{key}_DIGEST"] = item["digest"].removeprefix("sha256:")
        # No real authentication is required or passed to the fake service.
        env.pop("GH_TOKEN", None)
        env.pop("GITHUB_TOKEN", None)
        for mode in ("exact", "long", "short", "same-size", "download-failed", "list-failed"):
            target = root / mode
            result = subprocess.run([sys.executable, "-I", __file__, str(target)],
                                    env=dict(env, MOCK_MODE=mode), capture_output=True, text=True)
            assert "SECRET-URL" not in result.stderr, mode
            assert (result.returncode == 0) == (mode == "exact"), (mode, result.stderr)
            if mode == "exact":
                assert {str(x.relative_to(target)): x.read_bytes() for x in target.rglob("*") if x.is_file()} == {
                    f"{name}/{asset}": asset.encode() for name, assets in spec.items() for asset in assets}
            else:
                assert not target.exists(), mode
        print("Release archive CLI: exact binary path plus five refusal controls passed (stub gh only).")
        for label, edits in (
            ("wrong-producer-id", {"MENRVA_APK_ID": "975"}),
            ("wrong-producer-digest", {"MENRVA_APK_DIGEST": "0"*64}),
            ("missing-producer", {"MENRVA_APK_ID": "", "MENRVA_APK_DIGEST": ""}),
            ("partial-producer", {"MENRVA_APK_DIGEST": ""}),
            ("disabled-producer", {"MENRVA_MACOS_ID": "97", "MENRVA_MACOS_DIGEST": "0"*64}),
        ):
            target = root / label
            result = subprocess.run([sys.executable, "-I", __file__, str(target)],
                                    env=dict(env, MOCK_MODE="exact", **edits), capture_output=True, text=True)
            assert result.returncode != 0 and not target.exists(), label

        # A prior optional upload with no current successful producer output
        # is excluded; a retained successful prior-attempt output is valid.
        optional = metadata("release-desktop-macos-universal", b"optional", 90)
        augmented = rows + [optional]
        spec = dict(spec, **{"release-desktop-macos-universal": {"fixture.dmg"}})
        receipts = producer_receipts(env, spec, inventory["REQUIRED"])
        selected = select_artifacts(pages(augmented), spec, inventory["REQUIRED"], run_id, sha,
                                    repository_id, receipts)
        assert optional["name"] not in selected
        retained_env = dict(env, MENRVA_MACOS_ID="90", MENRVA_MACOS_DIGEST=optional["digest"].removeprefix("sha256:"))
        receipts = producer_receipts(retained_env, spec, inventory["REQUIRED"])
        selected = select_artifacts(pages(augmented), spec, inventory["REQUIRED"], run_id, sha,
                                    repository_id, receipts)
        assert selected[optional["name"]]["id"] == 90
        try:
            select_artifacts(pages(rows), spec, inventory["REQUIRED"], run_id, sha, repository_id, receipts)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted missing artifact with retained receipt")
        print("Producer outputs: five CLI refusals, stale optional exclusion, retained output and missing-output refusal passed.")
        # Both old and newly uploaded artifact records can appear together
        # (for example before a previous attempt's inventory entry disappears).
        # Exact producer receipts must select the current ID in either order.
        replacement = metadata("release-apk", b"earlier attempt", 91)
        current = next(item for item in rows if item["name"] == "release-apk")
        receipts = producer_receipts(env, spec, inventory["REQUIRED"])
        for order in (rows + [replacement], [replacement] + rows):
            select = select_artifacts(pages(order), spec, inventory["REQUIRED"], run_id, sha,
                                      repository_id, receipts)
            assert select["release-apk"] == current
        def refuse_receipt(items):
            try:
                select_artifacts(pages(items), spec, inventory["REQUIRED"], run_id, sha,
                                 repository_id, receipts)
            except ValueError:
                return
            raise AssertionError("accepted missing, substituted or duplicated receipt")
        others = [item for item in rows if item["name"] != "release-apk"]
        refuse_receipt(others + [replacement])
        altered = dict(current, digest=replacement["digest"])
        refuse_receipt(others + [altered, replacement])
        refuse_receipt(rows + [current])
        print("Current receipt selection: old/new in either order accepted; stale-only, digest mismatch, duplicate ID refused.")



def main():
    if sys.argv[1:] == ["--self-test"]:
        self_test()
        return
    require(len(sys.argv) == 2, "usage: release-download.py --self-test | INPUTS")
    environment = os.environ
    repository = environment["GITHUB_REPOSITORY"]
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository), "unsafe repository identity")
    sha = environment["GITHUB_SHA"]
    require(re.fullmatch(r"[0-9a-f]{40}", sha), "invalid workflow source SHA")
    run_id, repository_id = int(environment["GITHUB_RUN_ID"]), int(environment["GITHUB_REPOSITORY_ID"])
    require(run_id > 0 and repository_id > 0, "invalid workflow run identity")
    inventory = runpy.run_path(str(Path(__file__).with_name("release-inventory.py")))
    appimage = runpy.run_path(str(Path(__file__).with_name("linux") / "appimage-update.py"))
    version, mini = environment["VERSION"], environment["MINI_VERSION"]
    allowed, zsync = inventory["policy"](environment, version, appimage["locator"])
    expected = inventory["inventory"](version, mini, allowed, zsync)
    pages = json.loads(subprocess.check_output(["gh", "api", "--method", "GET", "--paginate", "--slurp",
        f"repos/{repository}/actions/runs/{run_id}/artifacts?per_page=100"], env=gh_environment()))
    receipts = producer_receipts(environment, expected, inventory["REQUIRED"])
    retrieve(pages, expected, inventory["REQUIRED"], run_id, sha, repository_id, repository,
             Path(sys.argv[1]), receipts=receipts)


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, ValueError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        raise SystemExit(str(error)) from error
