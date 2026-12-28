#!/usr/bin/env python3
"""Read exact native RPM header leaves without trusting failed database queries."""
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

# RPM arrays are traversed in lockstep; FILEMODES is the integer mode.
# https://rpm.org/docs/latest/man/rpm-queryformat.7.html
FILE_QUERY = r"[%{FILENAMES}\t%{FILEMODES}\n]"
NAME_QUERY = r"%{NAME}\n"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def query(arguments):
    return subprocess.check_output(["rpm", *arguments], env=dict(os.environ, LC_ALL="C"),
                                   text=True)


def parse(data):
    require(data.endswith("\n"), "incomplete RPM manifest")
    entries = {}
    for row in data.split("\n")[:-1]:
        name, sep, mode_text = row.partition("\t")
        require(sep and name.startswith("/usr/") and not any(c in name for c in "\0\r\n")
                and not any(part in ("", ".", "..") for part in name[1:].split("/"))
                and name not in entries and re.fullmatch(r"[0-9]+", mode_text),
                f"malformed RPM payload entry: {row!r}")
        mode = int(mode_text)
        require(0 <= mode <= 0o177777 and stat.S_IFMT(mode) in
                (stat.S_IFDIR, stat.S_IFREG, stat.S_IFLNK), f"unsupported RPM file mode: {name}")
        entries[name] = mode
    require(any(not stat.S_ISDIR(mode) for mode in entries.values()), "empty RPM leaf inventory")
    return entries


def from_archive(package):
    return parse(query(["-qp", "--qf", FILE_QUERY, package]))


def from_database(package):
    return parse(query(["-q", "--qf", FILE_QUERY, package]))


def encode(entries):
    return "".join(f"{name}\t{mode}\n" for name, mode in sorted(entries.items()))


def database_absent(name):
    # A single-package query's nonzero status does not prove absence. Require
    # a successfully observed installed-package database, then exact membership.
    names = query(["-qa", "--qf", NAME_QUERY])
    require(names.endswith("\n") and all(names.split("\n")[:-1]), "unavailable RPM database")
    require(name not in names.splitlines(), f"RPM package still present: {name}")


def leaves(entries):
    return {name for name, mode in entries.items() if not stat.S_ISDIR(mode)}


def verify_absent(entries, root=Path("/")):
    for name in sorted(leaves(entries)):
        require(not os.path.lexists(root / name.lstrip("/")), f"RPM package path retained: {name}")


def verify_installed(expected, package, root=Path("/")):
    actual = from_database(package)
    require(actual == expected, "installed RPM header inventory differs from archive")
    for name in leaves(expected):
        path = root / name.lstrip("/")
        require(os.path.lexists(path) and stat.S_IFMT(path.lstat().st_mode) ==
                stat.S_IFMT(expected[name]), f"installed RPM leaf missing or different type: {name}")


def main(args):
    if len(args) == 2 and args[0] == "archive":
        print(encode(from_archive(args[1])), end="")
    elif len(args) == 2 and args[0] == "database-absent":
        database_absent(args[1])
    elif len(args) == 2 and args[0] == "absent":
        verify_absent(parse(Path(args[1]).read_text()))
    elif len(args) == 3 and args[0] == "installed":
        verify_installed(parse(Path(args[1]).read_text()), args[2])
    elif len(args) == 3 and args[0] == "disjoint":
        a, b = [parse(Path(path).read_text()) for path in args[1:]]
        require(not leaves(a) & leaves(b), "RPM package pair claims a shared payload leaf")
    else:
        raise ValueError("invalid RPM inventory arguments")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"RPM qualification refused: {error}") from error
