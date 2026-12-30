#!/usr/bin/env python3
"""Print bounded parser diagnostics after a failed Semgrep CE scan or receipt."""

import json
import os
import re
import stat
import subprocess
import sys
from pathlib import Path


# Only ordinary already-tracked source names can appear in public diagnostics.
# Never print arbitrary scanner paths, messages, snippets, rule IDs or exceptions.
SOURCE_SUFFIXES = frozenset({
    "rs", "kt", "kts", "swift", "py", "sh", "c", "h", "cpp", "hpp",
    "java", "js", "jsx", "ts", "tsx", "go", "rb", "php", "cs",
    "wgsl", "glsl", "lua", "yml", "yaml", "toml", "xml", "nix", "json", "plist",
})
# Known tracked shell entrypoints without suffixes. Their names alone are
# not sufficient: source_name and checkout/scanned identity still apply.
EXTENSIONLESS_SOURCES = frozenset({
    "android/gradlew", "packaging/linux/AppRun", "packaging/linux/procraft-launch",
})
SOURCE_ROOTS = (
    ".github/workflows/", "android/", "crates/", "desktop/", "ios/",
    "mini/", "packaging/", "plugins/", "sdk/", "tools/",
)
COMPONENT = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,63}")
SENSITIVE = re.compile(
    r"secret|credential|password|passwd|token|private|api[_.-]?key|"
    r"access[_.-]?key|auth|cookie|session|cert|\.env|gh[pousr]_|github_pat_|"
    r"sk[-_]|xox[baprs]-|glpat[-_]|npm_|pypi[-_]|hf_|"
    r"(?:akia|asia)[a-z0-9]{16}|aiza[a-z0-9_-]{35}|ya29[._-]|"
    r"eyj[a-z0-9_-]+\.eyj[a-z0-9_-]+|[A-Za-z0-9]{33,}|[0-9a-f]{20,}",
    re.IGNORECASE,
)
OPAQUE_MIXED = re.compile(r"[A-Za-z0-9_-]{20,}")
MAX_SPANS = 64


def source_type(value):
    if isinstance(value, str) and len(value) <= 240:
        if value.removeprefix("./") in EXTENSIONLESS_SOURCES:
            return "sh"
        suffix = value.rsplit(".", 1)[-1]
        if suffix in SOURCE_SUFFIXES:
            return suffix
    return "unknown"


def unknown_source_reason(value):
    # Use only fixed categories. A missing span or an unrecognized path
    # class is not evidence of any particular failing source.
    if not isinstance(value, str):
        return "missing or non-string path"
    if not value:
        return "empty path"
    if len(value) > 240:
        return "overlong path"
    return "unrecognized source class"


def source_name(value):
    if not isinstance(value, str) or not 1 <= len(value) <= 240:
        return None
    value = value.removeprefix("./")
    if (not value.startswith(SOURCE_ROOTS)
            or source_type(value) == "unknown"
            or SENSITIVE.search(value)):
        return None
    parts = value.split("/")
    if not all(COMPONENT.fullmatch(part) or (i == 0 and part == ".github")
               for i, part in enumerate(parts)):
        return None
    # Uncertain credential-shaped strings are withheld even in a tracked
    # filename: long URL-safe mixed letter/digit runs are not ordinary names.
    if any(any(c.isalpha() for c in run) and any(c.isdigit() for c in run)
           for part in parts for run in OPAQUE_MIXED.findall(part)):
        return None
    return value


def git_output(*args):
    return subprocess.run(
        ["git", *args], check=True, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, timeout=2,
    ).stdout


def checkout_root():
    # This diagnostic runs at the checked-out repository root. Never resolve
    # scanner paths against another checkout or an arbitrary current directory.
    try:
        raw = git_output("rev-parse", "--show-toplevel")
        if len(raw) > 4096 or not raw.endswith(b"\n"):
            return None
        value = os.fsdecode(raw.removesuffix(b"\n"))
        if any(c in value for c in ("\n", "\r", "\0")):
            return None
        root = Path(value)
        if not root.is_absolute() or root.resolve(strict=True) != Path.cwd():
            return None
        return Path.cwd()
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError):
        return None


def checkout_identity(root, name):
    # Walk only the already-approved tracked/scanned path, never an untracked
    # filename or an external target through a symbolic link.
    current = root
    parts = name.split("/")
    identity = []
    for i, part in enumerate(parts):
        current /= part
        info = current.lstat()
        if i + 1 < len(parts):
            if not stat.S_ISDIR(info.st_mode):
                return None
        elif not stat.S_ISREG(info.st_mode) or not 0 < info.st_size <= 1024 * 1024:
            return None
        identity.append((info.st_dev, info.st_ino, info.st_mode, info.st_size,
                         info.st_mtime_ns, info.st_ctime_ns))
    return identity


def checkout_matches(root, name, oid):
    # Verify the bytes Git would identify at that already-tracked checkout
    # path, not source contents from the report. No object write or raw output.
    try:
        before = checkout_identity(root, name)
        if before is None:
            return False
        digest = git_output("hash-object", "--no-filters", "--", name)
        return (digest == oid.encode("ascii") + b"\n"
                and checkout_identity(root, name) == before)
    except (OSError, ValueError, MemoryError, subprocess.SubprocessError):
        return False


def tracked_sources():
    # Source of path identity is the checked-out commit, not report text,
    # an untracked filesystem path, or a scanner-provided filename.
    try:
        raw = git_output("ls-tree", "-r", "-z", "--full-tree", "HEAD")
        if len(raw) > 4 * 1024 * 1024:
            return {}
        sources = {}
        for entry in raw.split(b"\0"):
            if not entry:
                continue
            meta, name = entry.split(b"\t", 1)
            mode, kind, oid = meta.split()
            if mode not in (b"100644", b"100755") or kind != b"blob":
                continue
            try:
                name = name.decode("ascii")
            except UnicodeError:
                continue
            if (source_name(name) == name
                    and re.fullmatch(rb"[0-9a-f]{40}|[0-9a-f]{64}", oid)):
                sources[name] = oid.decode("ascii")
        return sources
    except (OSError, ValueError, MemoryError, subprocess.SubprocessError):
        return {}


def line_limit(oid):
    # Check numbers against the tracked blob, without emitting source.
    # Large/invalid objects simply keep the location withheld.
    try:
        size = int(git_output("cat-file", "-s", oid))
        if not 0 < size <= 1024 * 1024:
            return 0
        source = git_output("cat-file", "blob", oid)
        if len(source) != size:
            return 0
        # Accept the EOF position one line after a final newline.
        return source.count(b"\n") + 1
    except (OSError, ValueError, MemoryError, subprocess.SubprocessError):
        return 0


def partial_locations(report, errors):
    root = checkout_root()
    tracked = tracked_sources() if root is not None else {}
    paths = report.get("paths")
    scanned = paths.get("scanned") if isinstance(paths, dict) else None
    scanned = ({name for value in scanned if (name := source_name(value)) is not None}
               if isinstance(scanned, list) else set())
    out = []
    limits = {}
    records = 0
    omitted = 0
    for record in errors:
        match record:
            case {"code": 3, "type": ["PartialParsing", list() as spans]}:
                if type(record["code"]) is not int:
                    continue
            case _:
                continue
        records += 1
        if not spans:
            spans = [None]
        remaining = MAX_SPANS - len(out)
        omitted += max(0, len(spans) - remaining)
        for ordinal, span in enumerate(spans[:remaining], 1):
            prefix = f"Semgrep partial record {records} span {ordinal}: "
            if isinstance(span, dict):
                value = span.get("path")
                name = source_name(value)
                start = span.get("start")
                end = span.get("end")
                first = start.get("line") if isinstance(start, dict) else None
                last = end.get("line") if isinstance(end, dict) else None
                if (name in tracked and name in scanned
                        and type(first) is int and type(last) is int
                        and 1 <= first <= last <= 1_000_000):
                    if name not in limits:
                        limits[name] = (line_limit(tracked[name])
                                        if checkout_matches(root, name, tracked[name]) else 0)
                    if last <= limits[name]:
                        # Use the Git inventory's identical canonical name.
                        out.append(f"{prefix}{name} lines {first}-{last}")
                        continue
                kind = source_type(value)
                reason = (f" (reason: {unknown_source_reason(value)})"
                          if kind == "unknown" else "")
                out.append(f"{prefix}location withheld (source type {kind}){reason}")
            else:
                out.append(f"{prefix}location withheld (source type unknown)"
                           " (reason: absent or malformed span)")
    if omitted:
        out.append(f"Semgrep partial location records omitted by limit={omitted}")
    return out


def summarize(path):
    # Bound this optional diagnostic only. Never echo raw JSON or exceptions.
    limit = 32 * 1024 * 1024
    try:
        with path.open("rb") as source:
            raw = source.read(limit + 1)
        if len(raw) > limit:
            return "Semgrep error counts unavailable (report exceeds 32 MiB)."
        report = json.loads(raw)
    except (OSError, ValueError, RecursionError, MemoryError):
        return "Semgrep error counts unavailable (missing or unreadable JSON)."
    if not isinstance(report, dict) or report.get("version") != "1.190.0":
        return "Semgrep error counts unavailable (unexpected report version)."
    errors = report.get("errors")
    if not isinstance(errors, list):
        return "Semgrep error counts unavailable (missing error inventory)."

    # Count records, not locations. PartialParsing carries an array of source spans.
    syntax = lexical = partial = code3 = 0
    for error in errors:
        if isinstance(error, dict) and error.get("code") == 3:
            code3 += 1
        match error:
            case {"type": "Syntax error"}:
                syntax += 1
            case {"type": "Lexical error"}:
                lexical += 1
            case {"type": ["PartialParsing", list()]}:
                partial += 1
    other = len(errors) - syntax - lexical - partial
    counts = (f"Semgrep error records={len(errors)} (code 3={code3}) "
              f"syntax={syntax} lexical={lexical} partial={partial} other={other}")
    if not partial:
        return counts
    try:
        locations = partial_locations(report, errors)
    except (ValueError, MemoryError, RecursionError):
        locations = ["Semgrep partial locations unavailable."]
    return "\n".join([counts, *locations])


if __name__ == "__main__":
    print(summarize(Path(sys.argv[1])))
