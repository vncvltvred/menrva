#!/usr/bin/env python3
"""Generate Menrva source-line badges from a committed tree or the staged Git index."""
from __future__ import annotations

import argparse
import codecs
from collections import Counter
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import stat
import subprocess
import sys
import tempfile
from xml.sax.saxutils import escape

LANGUAGES = {
    ".rs": "Rust",
    ".kt": "Kotlin",
    ".kts": "Kotlin",
    ".swift": "Swift",
    ".wgsl": "WGSL",
    ".py": "Python",
    ".sh": "Shell",
    ".java": "Java",
    ".ps1": "PowerShell",
    ".nix": "Nix",
}
ORDER = ["Total", "Rust", "Kotlin", "Swift", "WGSL", "Python", "Shell", "Java", "PowerShell", "Nix"]
SLUG = {name: name.lower() for name in ORDER}


BADGE_DIR = "docs/images/menrva-showcase/line-counts"
ASSETS = tuple(f"{BADGE_DIR}/{SLUG[name]}.svg" for name in ORDER) + (f"{BADGE_DIR}/counts.json",)
REGULAR = (b"100644", b"100755")
METHOD_SUFFIX = (
    "Empty files have zero lines; an unterminated final line counts once. Includes inherited and fork source; "
    "counts only regular tracked source blobs with the listed extensions, including .kts as Kotlin. "
    "No untracked files, working-tree-only edits or downloaded runtime dependencies are counted."
)

# Normal pre-commit uses the exact index Git provided. Deliberately do
# not install a pre-applypatch hook: git am must replay patches exactly.
HOOK = b'''#!/bin/sh
set -eu
repo=$(git rev-parse --show-toplevel)
if command -v python3 >/dev/null 2>&1; then
    exec python3 "$repo/tools/generate_loc_badges.py" --repo "$repo" --index --stage
elif command -v py >/dev/null 2>&1; then
    exec py -3 "$repo/tools/generate_loc_badges.py" --repo "$repo" --index --stage
elif command -v python >/dev/null 2>&1; then
    exec python "$repo/tools/generate_loc_badges.py" --repo "$repo" --index --stage
else
    echo "Menrva LOC: Python 3 is required to update the generated badges." >&2
    exit 1
fi
'''


@dataclass(frozen=True)
class Entry:
    mode: bytes
    oid: bytes
    path: bytes


def run_git(repo, *args, data=None, allowed=(0,)):
    result = subprocess.run(
        ["git", "-C", str(repo), *args], input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    if result.returncode not in allowed:
        raise RuntimeError(f"git {args[0]}: {result.stderr.decode(errors='replace').strip() or result.returncode}")
    return result


def git(repo, *args, data=None):
    return run_git(repo, *args, data=data).stdout


def records(data):
    return [item for item in data.split(b"\0") if item]


def root_for(repo):
    return Path(os.fsdecode(git(repo, "rev-parse", "--show-toplevel").rstrip(b"\n"))).resolve()


def index_entries(repo):
    # Intent-to-add has an empty stage-0 placeholder, but will not be
    # committed. Contrast the cached diff's two explicit ITA policies.
    visible = set(records(git(repo, "diff", "--cached", "--name-only", "-z",
                              "--no-renames", "--ita-visible-in-index")))
    invisible = set(records(git(repo, "diff", "--cached", "--name-only", "-z",
                                "--no-renames", "--ita-invisible-in-index")))
    ita = visible - invisible
    entries = []
    for line in records(git(repo, "ls-files", "--stage", "-z")):
        meta, path = line.split(b"\t", 1)
        mode, oid, stage = meta.split()
        if stage != b"0":
            raise RuntimeError("Resolve unmerged index entries before regenerating LOC badges.")
        if path not in ita:
            entries.append(Entry(mode, oid, path))
    return tuple(sorted(entries, key=lambda e: e.path))


def tree_entries(repo, revision):
    commit = git(repo, "rev-parse", "--verify", revision + "^{commit}").decode().strip()
    tree = git(repo, "rev-parse", commit + "^{tree}").decode().strip()
    entries = []
    for line in records(git(repo, "ls-tree", "-r", "-z", commit)):
        meta, path = line.split(b"\t", 1)
        mode, kind, oid = meta.split()
        if kind == b"blob":
            entries.append(Entry(mode, oid, path))
    return commit, tree, tuple(sorted(entries, key=lambda e: e.path))


def source_language(entry):
    if entry.mode not in REGULAR:
        return None
    path = entry.path.decode("utf-8", "surrogateescape")
    return LANGUAGES.get(PurePosixPath(path).suffix)


def count_entries(repo, entries):
    lines, files, cached = Counter(), Counter(), {}
    digest = hashlib.sha256(b"Menrva LOC source blobs v1\0")
    candidates = [(e, source_language(e)) for e in entries if source_language(e)]
    with subprocess.Popen(["git", "-C", str(repo), "cat-file", "--batch"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        assert proc.stdin and proc.stdout
        try:
            for entry, language in candidates:
                for field in (entry.path, entry.mode, entry.oid):
                    digest.update(len(field).to_bytes(8, "big"))
                    digest.update(field)
                if entry.oid not in cached:
                    proc.stdin.write(entry.oid + b"\n")
                    proc.stdin.flush()
                    header = proc.stdout.readline().split()
                    if len(header) != 3 or header[0] != entry.oid or header[1] != b"blob":
                        raise RuntimeError(f"Unexpected Git blob for {os.fsdecode(entry.path)}")
                    remaining = int(header[2])
                    count, last = 0, b""
                    decoder = codecs.getincrementaldecoder("utf-8")("strict")
                    while remaining:
                        chunk = proc.stdout.read(min(65536, remaining))
                        if not chunk:
                            raise RuntimeError(f"Incomplete Git blob for {os.fsdecode(entry.path)}")
                        remaining -= len(chunk)
                        decoder.decode(chunk)
                        count += chunk.count(b"\n")
                        last = chunk[-1:]
                    decoder.decode(b"", final=True)
                    if proc.stdout.read(1) != b"\n":
                        raise RuntimeError(f"Incomplete Git blob for {os.fsdecode(entry.path)}")
                    cached[entry.oid] = count + int(bool(last and last != b"\n"))
                lines[language] += cached[entry.oid]
                files[language] += 1
            proc.stdin.close()
            if proc.wait() != 0:
                raise RuntimeError("Git blob reader failed")
        except BaseException:
            proc.kill()
            raise
    return lines, files, digest.hexdigest()


def receipt_for(repo, entries, *, index, commit=None, tree=None):
    lines, files, snapshot = count_entries(repo, entries)
    if index:
        receipt = {"basis": "staged Git index (stage 0; intent-to-add excluded)"}
        basis = "commit-eligible index blobs"
    else:
        receipt = {"commit": commit, "tree": tree}
        basis = "regular tracked blobs at a committed tree"
    receipt.update(
        source_snapshot_sha256=snapshot,
        total_source_lines=sum(lines.values()),
        lines={name: lines[name] for name in ORDER[1:]},
        files={name: files[name] for name in ORDER[1:]},
        source_extensions=LANGUAGES,
        method=f"Counts physical lines (including tests, comments and blanks) from {basis}. " + METHOD_SUFFIX,
    )
    return receipt


# Preserve the approved README badge appearance exactly.
def badge(label: str, value: int, accent: str) -> str:
    number = f"{value:,}"
    left = max(42, 16 + 7 * len(label))
    right = 16 + 7 * len(number)
    width = left + right
    label_x = left / 2
    value_x = left + right / 2
    title = escape(f"{label}: {number} tracked source lines")
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="24" '
        f'viewBox="0 0 {width} 24" role="img" aria-label="{title}">'
        f'<title>{title}</title><defs><clipPath id="r"><rect width="{width}" '
        f'height="24" rx="5"/></clipPath></defs><g clip-path="url(#r)">'
        f'<rect width="{left}" height="24" fill="#242128"/>'
        f'<rect x="{left}" width="{right}" height="24" fill="{accent}"/></g>'
        f'<g font-family="Verdana,DejaVu Sans,sans-serif" font-size="11" '
        f'font-weight="600" text-anchor="middle">'
        f'<text x="{label_x}" y="16" fill="#f3ecdf">{escape(label)}</text>'
        f'<text x="{value_x}" y="16" fill="#fff7ea">{number}</text></g></svg>\n'
    )



def render(receipt):
    result = {}
    for language in ORDER:
        value = receipt["total_source_lines"] if language == "Total" else receipt["lines"][language]
        accent = "#692a43" if language in ("Total", "Rust", "Kotlin") else (
            "#17645f" if language in ("Swift", "WGSL", "Python") else "#69532e"
        )
        label = "Source lines" if language == "Total" else language
        result[f"{BADGE_DIR}/{SLUG[language]}.svg"] = badge(label, value, accent).encode("utf-8")
    result[f"{BADGE_DIR}/counts.json"] = (json.dumps(receipt, indent=2) + "\n").encode("utf-8")
    return result


def hash_blob(repo, data, *, path=None, write=False):
    args = ["hash-object"]
    if path is not None:
        args.append("--path=" + path)
    if write:
        args.append("-w")
    args.append("--stdin")
    return git(repo, *args, data=data).strip()


def safe_asset_path(repo, name):
    path = repo / name
    for parent in path.parents:
        if parent == repo:
            break
        if parent.is_symlink():
            raise RuntimeError(f"Refusing generated asset under symlink: {name}")
    if not stat.S_ISREG(path.lstat().st_mode):
        raise RuntimeError(f"Refusing non-regular generated asset: {name}")
    return path


def atomic_write(path, data, permissions):
    fd, name = tempfile.mkstemp(prefix=".menrva-loc-", dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
        os.chmod(name, permissions)
        os.replace(name, path)
    finally:
        try:
            os.unlink(name)
        except FileNotFoundError:
            pass


def stage_badges(repo):
    initial = index_entries(repo)
    by_path = {os.fsdecode(e.path): e for e in initial}
    readme = by_path.get("README.md")
    if readme is None or readme.mode not in REGULAR:
        print("Menrva LOC: staged README has no line-count badges; skipped.")
        return
    readme_text = git(repo, "cat-file", "blob", readme.oid.decode())
    refs = [name for name in ASSETS[:-1] if name.encode() in readme_text]
    if not refs:
        print("Menrva LOC: staged README has no line-count badges; skipped.")
        return
    # Git named-path commits prepare a separate next-index-*.lock and
    # also update the real index independently. Changing generated assets
    # in the former would leave reverse staged changes in the latter.
    index_name = PurePosixPath(os.environ.get("GIT_INDEX_FILE", "").replace("\\", "/")).name
    if index_name.startswith("next-index-") and index_name.endswith(".lock"):
        raise RuntimeError("Named-path git commit uses a separate temporary index. Stage the desired paths with git add, then run git commit without a pathspec.")
    if len(refs) != len(ASSETS) - 1:
        raise RuntimeError("Staged README only references some of the expected Menrva LOC badges; refusing partial update.")
    if any(name not in by_path or by_path[name].mode not in REGULAR for name in ASSETS):
        raise RuntimeError("Stage the final README's ten generated SVGs and counts.json first; missing/deleted assets are not recreated.")
    flags = records(git(repo, "ls-files", "-v", "-z", "--", *ASSETS))
    if len(flags) != len(ASSETS) or any(not item.startswith(b"H ") for item in flags):
        raise RuntimeError("Generated LOC assets must be normal tracked entries (no skip-worktree or assume-unchanged flags).")
    filemode = run_git(repo, "config", "--bool", "core.filemode", allowed=(0, 1))
    check_mode = filemode.returncode == 1 or filemode.stdout.strip() == b"true"
    snapshots = {}
    for name in ASSETS:
        entry = by_path[name]
        path = safe_asset_path(repo, name)
        permissions = stat.S_IMODE(path.stat().st_mode)
        data = path.read_bytes()
        if hash_blob(repo, data, path=name) != entry.oid or (
            check_mode and bool(permissions & stat.S_IXUSR) != (entry.mode == b"100755")
        ):
            raise RuntimeError(f"Generated badge is dirty or partially staged: {name}; stage or restore it explicitly.")
        snapshots[name] = (path, data, permissions)

    receipt = receipt_for(repo, initial, index=True)
    rendered = render(receipt)
    changes = {}
    for name, data in rendered.items():
        oid = hash_blob(repo, data)
        if oid != by_path[name].oid:
            if hash_blob(repo, data, path=name) != oid:
                raise RuntimeError(f"Git clean filter would alter generated badge bytes: {name}")
            changes[name] = (data, oid)
    if not changes:
        print(f"Menrva LOC: {receipt['total_source_lines']:,} source lines; badges already current.")
        return

    def check_untouched():
        if index_entries(repo) != initial:
            raise RuntimeError("Git index changed during LOC counting; retry the commit.")
        for name, (path, data, permissions) in snapshots.items():
            if safe_asset_path(repo, name).read_bytes() != data or stat.S_IMODE(path.stat().st_mode) != permissions:
                raise RuntimeError(f"Generated badge changed during LOC counting: {name}; retry.")

    check_untouched()
    index_records = []
    for name, (data, oid) in changes.items():
        entry = by_path[name]
        if hash_blob(repo, data, write=True) != oid:
            raise RuntimeError(f"Unexpected Git object ID for generated badge: {name}")
        index_records.append(entry.mode + b" " + oid + b"\t" + entry.path + b"\0")
    written = []
    try:
        check_untouched()
        for name, (data, _) in changes.items():
            path, _, permissions = snapshots[name]
            atomic_write(path, data, permissions)
            written.append(name)
        if index_entries(repo) != initial:
            raise RuntimeError("Git index changed before staging LOC badges; retry the commit.")
        for name, (data, _) in changes.items():
            if safe_asset_path(repo, name).read_bytes() != data:
                raise RuntimeError(f"Generated badge changed before staging: {name}; retry.")
        # Stage exactly generated bytes in one Git index transaction. No
        # unstaged source files, README, or personality badge can be added.
        git(repo, "update-index", "-z", "--index-info", data=b"".join(index_records))
    except BaseException:
        for name in reversed(written):
            path, prior, permissions = snapshots[name]
            try:
                if safe_asset_path(repo, name).read_bytes() == changes[name][0]:
                    atomic_write(path, prior, permissions)
                else:
                    print(f"Menrva LOC: retained concurrent edit to {name}", file=sys.stderr)
            except (OSError, RuntimeError) as error:
                print(f"Menrva LOC: could not restore {name}: {error}", file=sys.stderr)
        raise
    print(f"Menrva LOC: {receipt['total_source_lines']:,} source lines; staged {len(changes)} generated asset(s).")


def install_hooks(repo):
    custom = run_git(repo, "config", "--get", "core.hooksPath", allowed=(0, 1))
    if custom.returncode == 0:
        raise RuntimeError("core.hooksPath is already configured; integrate the LOC command into your existing hooks manually.")
    # An existing pre-applypatch hook can delegate to pre-commit. Do not
    # silently change exact git am replay through such a chain.
    apply_location = Path(os.fsdecode(git(repo, "rev-parse", "--git-path", "hooks/pre-applypatch").rstrip(b"\n")))
    apply_path = apply_location if apply_location.is_absolute() else repo / apply_location
    if os.path.lexists(apply_path):
        raise RuntimeError("Existing pre-applypatch hook may delegate to pre-commit during git am. Nothing installed; review the hook chain first.")
    names = ("pre-commit",)
    paths = []
    for name in names:
        location = Path(os.fsdecode(git(repo, "rev-parse", "--git-path", f"hooks/{name}").rstrip(b"\n")))
        path = location if location.is_absolute() else repo / location
        paths.append(path)
    if any(os.path.lexists(path) for path in paths):
        raise RuntimeError("An existing requested hook was found. Nothing installed; chain the LOC command manually.")
    created = []
    try:
        for path in paths:
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as stream:
                created.append(path)
                stream.write(HOOK)
            path.chmod(0o755)
    except BaseException:
        for path in created:
            if path.is_file() and path.read_bytes() == HOOK:
                path.unlink()
        raise
    print("Menrva LOC: installed " + ", ".join(names) + ". No existing hook overwritten.")
    print("Menrva LOC: git am replay is unchanged. Refresh badges after applying a patch series with a normal commit.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path.cwd())
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--rev", help="committed tree (default HEAD)")
    source.add_argument("--index", action="store_true", help="commit-eligible stage-0 Git index")
    parser.add_argument("--out", type=Path, help="manual badge output directory")
    parser.add_argument("--stage", action="store_true", help="safely update and stage only approved LOC assets from index")
    parser.add_argument("--install-hook", action="store_true", help="install pre-commit without overwriting an existing hook")
    args = parser.parse_args()
    try:
        repo = root_for(args.repo.resolve())
        if args.install_hook:
            if args.stage or args.index or args.rev or args.out:
                parser.error("--install-hook cannot be combined with generation options")
            install_hooks(repo)
            return
        if args.stage:
            if not args.index or args.out:
                parser.error("--stage requires --index and uses the approved README badge paths")
            stage_badges(repo)
            return
        if args.index:
            receipt = receipt_for(repo, index_entries(repo), index=True)
        else:
            commit, tree, entries = tree_entries(repo, args.rev or "HEAD")
            receipt = receipt_for(repo, entries, index=False, commit=commit, tree=tree)
        # Explicit manual generation, retaining the existing historical mode.
        out = args.out or repo / BADGE_DIR
        out.mkdir(parents=True, exist_ok=True)
        for name, data in render(receipt).items():
            (out / PurePosixPath(name).name).write_bytes(data)
        print(json.dumps(receipt, indent=2))
    except (OSError, RuntimeError, ValueError) as error:
        print(f"Menrva LOC: {error}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
