#!/usr/bin/env python3
"""Isolated end-to-end regression test for Menrva's LOC commit hook."""
from pathlib import Path
from collections import Counter
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile

import generate_loc_badges as loc


def main():
    with tempfile.TemporaryDirectory(prefix="menrva-loc-test-") as tmp:
        base = Path(tmp)
        repo = base / "repo"
        repo.mkdir()
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        env["PATH"] = str(Path(sys.executable).parent) + os.pathsep + env.get("PATH", "")

        def git(*args, extra=None, ok=True):
            process = subprocess.run(["git", "-C", str(repo), *args], env={**env, **(extra or {})},
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            if ok and process.returncode:
                raise AssertionError((args, process.stdout.decode(errors="replace"), process.stderr.decode(errors="replace")))
            return process

        def output(*args, extra=None):
            return git(*args, extra=extra).stdout

        def write(name, data):
            f = repo / name
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(data)

        def verify():
            counts = json.loads(output("show", "HEAD:" + loc.BADGE_DIR + "/counts.json"))
            lines, files = Counter(), Counter()
            digest = hashlib.sha256(b"Menrva LOC source blobs v1\0")
            items = []
            for item in output("ls-tree", "-r", "-z", "HEAD").split(b"\0"):
                if not item:
                    continue
                meta, name = item.split(b"\t", 1)
                mode, kind, oid = meta.split()
                ext = Path(os.fsdecode(name)).suffix
                lang = loc.LANGUAGES.get(ext)
                if kind == b"blob" and mode in (b"100644", b"100755") and lang:
                    items.append((name, mode, oid, lang))
            for name, mode, oid, lang in sorted(items):
                data = output("cat-file", "blob", oid.decode())
                lines[lang] += len(data.splitlines()) if b"\r" not in data else (
                    data.count(b"\n") + int(bool(data and not data.endswith(b"\n")))
                )
                files[lang] += 1
                for value in (name, mode, oid):
                    digest.update(len(value).to_bytes(8, "big"))
                    digest.update(value)
            assert counts["source_snapshot_sha256"] == digest.hexdigest()
            assert counts["total_source_lines"] == sum(lines.values())
            assert counts["lines"] == {name: lines[name] for name in loc.ORDER[1:]}
            assert counts["files"] == {name: files[name] for name in loc.ORDER[1:]}
            assert "commit" not in counts and "tree" not in counts
            for name, data in loc.render(counts).items():
                assert output("show", "HEAD:" + name) == data, name
            assert output("show", "HEAD:" + loc.BADGE_DIR + "/method.svg") == b"personality badge untouched"
            return counts

        git("init", "-q", "-b", "main")
        git("config", "user.name", "Hook Test")
        git("config", "user.email", "hook-test@example.invalid")
        git("config", "core.autocrlf", "false")
        for fname in ["generate_loc_badges.py", "test_loc_hook.py"]:
            write("tools/" + fname, Path(__file__).with_name(fname).read_bytes())
        readme = "\n".join(f'<img src="{name}" alt="original">' for name in loc.ASSETS[:-1]).encode()
        write("README.md", readme)
        write("src.rs", b"one\n")
        write("one.kt", b"one")
        write("zero.nix", b"")
        write("space name.java", b"// one\n")
        if os.name != "nt":
            write("new\nline.rs", b"// one\n")
            (repo / "link.rs").symlink_to("src.rs")
        zero = {"total_source_lines": 0, "lines": {name: 0 for name in loc.ORDER[1:]}}
        for name, data in loc.render(zero).items():
            write(name, data)
        write(loc.BADGE_DIR + "/method.svg", b"personality badge untouched")
        git("add", "--", ".")
        pre_applypatch = repo / ".git/hooks/pre-applypatch"
        pre_applypatch.write_bytes(b"#!/bin/sh\nexec .git/hooks/pre-commit\n")
        blocked = subprocess.run([sys.executable, str(repo / "tools/generate_loc_badges.py"),
                                  "--repo", str(repo), "--install-hook"], env=env, capture_output=True)
        assert blocked.returncode != 0 and b"Existing pre-applypatch" in blocked.stderr
        assert pre_applypatch.read_bytes() == b"#!/bin/sh\nexec .git/hooks/pre-commit\n"
        assert not (repo / ".git/hooks/pre-commit").exists()
        pre_applypatch.unlink()
        install = subprocess.run([sys.executable, str(repo / "tools/generate_loc_badges.py"),
                                  "--repo", str(repo), "--install-hook"], env=env, capture_output=True)
        assert install.returncode == 0, install.stderr
        hook = repo / ".git/hooks/pre-commit"
        initial_hook = hook.read_bytes()
        assert not (repo / ".git/hooks/pre-applypatch").exists()
        duplicate = subprocess.run([sys.executable, str(repo / "tools/generate_loc_badges.py"),
                                    "--repo", str(repo), "--install-hook"], env=env, capture_output=True)
        assert duplicate.returncode != 0 and hook.read_bytes() == initial_hook
        git("commit", "-qm", "initial")
        verify()

        # The actual index, not current working files, including an
        # unterminated final line and intent-to-add excluded.
        write("src.rs", b"one\ntwo")
        git("add", "--", "src.rs")
        write("src.rs", b"working tree\nnot staged\nthree\n")
        write("untracked.py", b"untracked\n")
        write("intent.kt", b"intent only")
        git("add", "-N", "--", "intent.kt")
        git("commit", "-qm", "partially staged")
        assert output("show", "HEAD:src.rs") == b"one\ntwo"
        assert (repo / "src.rs").read_bytes() == b"working tree\nnot staged\nthree\n"
        assert git("cat-file", "-e", "HEAD:intent.kt", ok=False).returncode != 0
        assert git("cat-file", "-e", "HEAD:untracked.py", ok=False).returncode != 0
        assert (repo / "README.md").read_bytes() == readme
        verify()

        # Refuse dirty and partially staged generated files, no overwrite.
        badge = loc.BADGE_DIR + "/rust.svg"
        saved = (repo / badge).read_bytes()
        write("one.kt", b"extra\nlines\n")
        git("add", "--", "one.kt")
        head = output("rev-parse", "HEAD")
        write(badge, b"dirty generated asset")
        blocked = git("commit", "-qm", "must refuse", ok=False)
        assert blocked.returncode != 0 and b"dirty or partially staged" in blocked.stderr
        assert output("rev-parse", "HEAD") == head and (repo / badge).read_bytes() == b"dirty generated asset"
        git("add", "--", badge)
        write(badge, b"partially staged generated asset")
        blocked = git("commit", "-qm", "must refuse partial", ok=False)
        assert blocked.returncode != 0 and (repo / badge).read_bytes() == b"partially staged generated asset"
        assert output("show", ":" + badge) == b"dirty generated asset"
        git("restore", "--staged", "--worktree", "--", badge)
        assert (repo / badge).read_bytes() == saved
        git("commit", "-qm", "safe after restoration")
        verify()
        git("mv", "one.kt", "one.swift")
        git("rm", "-q", "zero.nix")
        git("commit", "-qm", "source rename and deletion")
        verify()

        # Unrelated commit leaves all generated artifacts exact/no-op.
        old_receipt = output("show", "HEAD:" + loc.BADGE_DIR + "/counts.json")
        write("notes.md", b"documentation change\n")
        git("add", "--", "notes.md")
        git("commit", "-qm", "non-source change")
        assert output("diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD").strip() == b"notes.md"
        assert output("show", "HEAD:" + loc.BADGE_DIR + "/counts.json") == old_receipt
        verify()

        # A named-path commit uses Git's separate temporary next-index.
        # Refuse before creating reverse staged badge changes in real index.
        write("src.rs", b"named path\n")
        write("one.swift", b"other staged source\n")
        git("add", "--", "one.swift")
        before_named_index = output("diff", "--cached", "--raw", "-z")
        head = output("rev-parse", "HEAD")
        named = git("commit", "-qm", "must refuse named", "--", "src.rs", ok=False)
        assert named.returncode != 0 and b"Named-path git commit" in named.stderr
        assert output("rev-parse", "HEAD") == head
        assert output("diff", "--cached", "--raw", "-z") == before_named_index
        assert (repo / "src.rs").read_bytes() == b"named path\n"
        assert output("show", ":" + loc.BADGE_DIR + "/counts.json") == old_receipt
        git("reset", "--hard", "-q", "HEAD")

        # If a later hook rejects a normal commit, the generated files stay
        # staged like any other pre-commit update; retry does not lose work.
        commit_msg = repo / ".git/hooks/commit-msg"
        commit_msg.write_bytes(b"#!/bin/sh\nexit 1\n")
        commit_msg.chmod(0o755)
        write("src.rs", b"accepted staging\nnot yet committed\n")
        git("add", "--", "src.rs")
        head = output("rev-parse", "HEAD")
        rejected = git("commit", "-qm", "must refuse message", ok=False)
        assert rejected.returncode != 0 and output("rev-parse", "HEAD") == head
        assert output("show", ":" + loc.BADGE_DIR + "/counts.json") != old_receipt
        assert (repo / (loc.BADGE_DIR + "/counts.json")).read_bytes() == output("show", ":" + loc.BADGE_DIR + "/counts.json")
        commit_msg.unlink()
        git("commit", "-qm", "retry after message rejection")
        verify()
        old_receipt = output("show", "HEAD:" + loc.BADGE_DIR + "/counts.json")

        # git am must replay the exact donor tree, not trigger regeneration.
        git("reset", "--hard", "-q", "HEAD")
        git("switch", "-qc", "donor")
        write("src.rs", b"donor\nsource\nnew line\n")
        git("add", "--", "src.rs")
        git("-c", "core.hooksPath=" + str(base / "disabled-hooks"), "commit", "-qm", "donor patch")
        donor_tree = output("rev-parse", "HEAD^{tree}")
        patch = base / "donor.patch"
        patch.write_bytes(output("format-patch", "-1", "--stdout"))
        git("switch", "-q", "main")
        git("am", str(patch))
        assert output("rev-parse", "HEAD^{tree}") == donor_tree
        assert output("show", "HEAD:" + loc.BADGE_DIR + "/counts.json") == old_receipt
        git("commit", "--allow-empty", "-qm", "refresh after exact replay")
        verify()

        # Explicit alternate index has precise staged contents and the normal
        # index itself is not touched by the hook.
        alt = str(base / "alternate-index")
        alt_env = {"GIT_INDEX_FILE": alt}
        git("read-tree", "HEAD", extra=alt_env)
        normal_before = (repo / ".git/index").read_bytes()
        write("src.rs", b"alternate\nindex\nfour\nlines\n")
        git("add", "--", "src.rs", extra=alt_env)
        write("src.rs", b"alternate worktree only\n")
        git("commit", "-qm", "alternate index", extra=alt_env)
        assert output("show", "HEAD:src.rs") == b"alternate\nindex\nfour\nlines\n"
        assert (repo / "src.rs").read_bytes() == b"alternate worktree only\n"
        assert (repo / ".git/index").read_bytes() == normal_before
        verify()

        print("PASS: normal/partial staged commits; empty and unterminated source; ITA/untracked/symlink exclusion; "
              "dirty badge refusal; extension rename/deletion; no-op non-source commit; named-path refusal; commit-msg retry; exact git am replay; "
              "alternate index; installer preserves existing hook and seven-badge namespace.")


if __name__ == "__main__":
    main()
