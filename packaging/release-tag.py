#!/usr/bin/env python3
"""Refuse release drafting when the remote tag no longer names the built commit.

This read gate is not a compare-and-swap operation on GitHub's remote ref.
"""
import json
import os
import re
import subprocess
import sys


SHA = re.compile(r"[0-9a-f]{40}", re.ASCII)
TAG = re.compile(r"v[0-9][A-Za-z0-9.-]{0,127}", re.ASCII)
REPOSITORY = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", re.ASCII)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def target(obj):
    require(isinstance(obj, dict), "missing Git object")
    kind, sha = obj.get("type"), obj.get("sha")
    require(kind in ("tag", "commit") and isinstance(sha, str) and SHA.fullmatch(sha),
            "invalid remote tag target")
    return kind, sha


def verify(repo, name, expected, read):
    require(REPOSITORY.fullmatch(repo) and TAG.fullmatch(name) and SHA.fullmatch(expected),
            "unsafe repository, release tag or commit")
    ref = f"refs/tags/{name}"
    endpoint = f"repos/{repo}/git/ref/tags/{name}"

    def read_ref():
        obj = read(endpoint)
        require(isinstance(obj, dict) and obj.get("ref") == ref, "remote response is not the exact release tag")
        return target(obj.get("object"))

    original = read_ref()
    kind, sha = original
    visited = set()
    while kind == "tag":
        require(sha not in visited and len(visited) < 16, "remote annotated tag chain is cyclic or too deep")
        visited.add(sha)
        obj = read(f"repos/{repo}/git/tags/{sha}")
        require(isinstance(obj, dict) and obj.get("sha") == sha, "remote annotated tag object changed")
        kind, sha = target(obj.get("object"))
    require(sha == expected, "remote release tag does not point to the built commit")
    # Re-read the exact ref after peeling; reject even an alias rewrite to
    # the same commit. This reduces, but cannot eliminate, the remote race.
    require(read_ref() == original, "remote release tag changed during verification")
    return sha


def gh_api(endpoint):
    return json.loads(subprocess.check_output(["gh", "api", "--method", "GET", endpoint]))


def self_test():
    import tempfile
    from pathlib import Path
    from unittest.mock import patch

    repo, name, expected = "fixture/repo", "v1.2.3", "a"*40
    other, tag1, tag2 = "b"*40, "c"*40, "d"*40
    endpoint = f"repos/{repo}/git/ref/tags/{name}"

    def ref(kind, sha, value=None):
        return {"ref": value or f"refs/tags/{name}", "object": {"type": kind, "sha": sha}}

    def tag(sha, kind, target_sha):
        return {"sha": sha, "object": {"type": kind, "sha": target_sha}}

    cases = (
        ("lightweight", [ref("commit", expected), ref("commit", expected)], {}, True),
        ("annotated", [ref("tag", tag1), ref("tag", tag1)], {tag1: tag(tag1, "commit", expected)}, True),
        ("nested", [ref("tag", tag1), ref("tag", tag1)],
         {tag1: tag(tag1, "tag", tag2), tag2: tag(tag2, "commit", expected)}, True),
        ("shifted-commit", [ref("commit", other)], {}, False),
        ("shifted-annotation", [ref("tag", tag1)], {tag1: tag(tag1, "commit", other)}, False),
        ("wrong-ref", [ref("commit", expected, "refs/tags/v1.2.30")], {}, False),
        ("ref-prefix-array", [[ref("commit", expected)]], {}, False),
        ("wrong-object-type", [ref("tree", expected)], {}, False),
        ("invalid-sha", [ref("commit", "oops")], {}, False),
        ("wrong-tag-object", [ref("tag", tag1)], {tag1: tag(tag2, "commit", expected)}, False),
        ("cycle", [ref("tag", tag1)], {tag1: tag(tag1, "tag", tag1)}, False),
        ("late-ref-shift", [ref("commit", expected), ref("commit", other)], {}, False),
        ("late-alias-rewrite", [ref("commit", expected), ref("tag", tag1)], {}, False),
    )
    for label, refs, tags, allowed in cases:
        def read(path):
            if path == endpoint:
                return refs.pop(0)
            return tags[path.rsplit("/", 1)[-1]]
        try:
            assert verify(repo, name, expected, read) == expected
        except ValueError:
            assert not allowed, label
        else:
            assert allowed, label

    # The actual command and environment path with a stub gh. It can return
    # only exact expected API responses and cannot contact a remote service.
    with tempfile.TemporaryDirectory(prefix="menrva-release-tag-") as tmp:
        root = Path(tmp)
        mock = root / "gh"
        mock.write_text("""#!/usr/bin/env python3
import json, os, sys
if sys.argv[1:] != ["api", "--method", "GET", "repos/fixture/repo/git/ref/tags/v1.2.3"]:
    sys.exit(97)
mode = os.environ["MOCK_CASE"]
if mode == "missing": sys.exit(1)
print(json.dumps({"ref":"refs/tags/v1.2.3","object":{"type":"commit","sha":("a" if mode=="exact" else "b")*40}}))
""")
        mock.chmod(0o755)
        env = dict(os.environ, PATH=tmp + os.pathsep + os.environ["PATH"],
                   GITHUB_REPOSITORY=repo, GITHUB_REF_NAME=name, GITHUB_SHA=expected)
        env.pop("GH_TOKEN", None)
        env.pop("GITHUB_TOKEN", None)
        for mode in ("exact", "shifted", "missing"):
            result = subprocess.run([sys.executable, "-I", __file__],
                                    env=dict(env, MOCK_CASE=mode), capture_output=True, text=True)
            assert (result.returncode == 0) == (mode == "exact"), (mode, result.stderr)
    print("Remote tag peel: 13 chain/ref controls and three actual CLI controls passed (stub gh only).")


def main():
    if sys.argv[1:] == ["--self-test"]:
        self_test()
        return
    require(len(sys.argv) == 1, "usage: release-tag.py [--self-test]")
    env = os.environ
    sha = verify(env["GITHUB_REPOSITORY"], env["GITHUB_REF_NAME"], env["GITHUB_SHA"], gh_api)
    print(f"Remote tag still names the built source {sha}.")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, ValueError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
