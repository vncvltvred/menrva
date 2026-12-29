#!/usr/bin/env python3
"""Admit the two native Linux release artifacts reported by this Cargo build."""
import argparse
import json
import os
from pathlib import Path
import stat
import sys

MACHINES = {"x86_64": 62, "aarch64": 183}
ROLES = (
    ("desktop/Cargo.toml", "desktop/src/main.rs", "menrva", ("bin",), "menrva"),
    ("desktop/web-view/Cargo.toml", "desktop/web-view/src/lib.rs",
     "procraft_web_view", ("cdylib", "rlib"), "libprocraft_web_view.so"),
)


def check(condition, message):
    if not condition:
        raise ValueError(message)


def absolute(value):
    check(isinstance(value, str) and value and
          not any(c in value for c in ("\0", "\n", "\r")),
          "invalid Cargo artifact path")
    result = Path(value)
    check(result.is_absolute(), "relative Cargo artifact path")
    return result


def unique_object(pairs):
    result = {}
    for name, value in pairs:
        check(name not in result, f"duplicate Cargo JSON field: {name}")
        result[name] = value
    return result


def target_types(value, expected):
    return (isinstance(value, list) and all(isinstance(v, str) for v in value)
            and sorted(value) == sorted(expected))


def select(report, root, target_dir, arch):
    root = root.resolve(strict=True)
    target_dir = target_dir.resolve(strict=True)
    manifests = {str((root / manifest).resolve(strict=True)): (source, name, kinds, filename)
                 for manifest, source, name, kinds, filename in ROLES}
    selected = {}
    finished = False
    for line in report:
        # Cargo's JSON format still allows ordinary stdout from proc macros.
        # Do not hide that output or treat it as an artifact filename.
        if not line.startswith("{"):
            sys.stderr.write(line)
            continue
        message = json.loads(line, object_pairs_hook=unique_object)
        check(isinstance(message, dict), "invalid Cargo JSON message")
        reason = message.get("reason")
        if reason is None:
            sys.stderr.write(line)
            continue
        check(not finished, "Cargo message after build completion")
        if reason == "build-finished":
            check(message.get("success") is True, "Cargo did not finish successfully")
            finished = True
            continue
        if reason != "compiler-artifact":
            if reason == "compiler-message":
                diagnostic = message.get("message", {})
                if isinstance(diagnostic, dict) and isinstance(diagnostic.get("rendered"), str):
                    sys.stderr.write(diagnostic["rendered"])
            continue
        manifest = str(absolute(message.get("manifest_path")).resolve())
        role = manifests.get(manifest)
        if role is None:
            continue
        source, name, kinds, filename = role
        target = message.get("target")
        check(isinstance(target, dict), "missing selected Cargo artifact target")
        if target.get("name") != name:
            # A selected package can emit its own build script as well.
            continue
        check(filename not in selected, f"ambiguous Cargo artifact: {name}")
        check(target_types(target.get("kind"), kinds)
              and target_types(target.get("crate_types"), kinds)
              and absolute(target.get("src_path")).resolve(strict=True)
              == (root / source).resolve(strict=True),
              f"wrong source or target kind for Cargo artifact: {name}")
        profile = message.get("profile")
        check(isinstance(profile, dict) and profile.get("test") is False,
              f"non-release test artifact: {name}")
        check(isinstance(message.get("fresh"), bool),
              f"missing Cargo artifact freshness: {name}")
        files = message.get("filenames")
        check(isinstance(files, list) and all(isinstance(v, str) for v in files),
              f"missing Cargo artifact filenames: {name}")
        paths = [absolute(v) for v in files]
        chosen = [p for p in paths if p.name == filename]
        check(len(chosen) == 1, f"missing or ambiguous Cargo filename: {name}")
        path = chosen[0]
        if kinds == ("bin",):
            check(absolute(message.get("executable")) == path,
                  "Cargo executable does not match the selected filename")
        else:
            check("executable" in message and message["executable"] is None,
                  "web-view Cargo artifact must be a library")
        selected[filename] = path
    check(finished, "missing Cargo build-finished message")
    check(set(selected) == {role[4] for role in ROLES},
          "current Cargo build did not report both Linux package artifacts")

    admitted = []
    for manifest, source, name, kinds, filename in ROLES:
        path = selected[filename]
        # The current invocation's final output, not a dep, test, guessed
        # sibling, other target directory, or previous packager work tree.
        check(not path.is_symlink(), f"symbolic Cargo artifact: {filename}")
        path = path.resolve(strict=True)
        try:
            relative = path.relative_to(target_dir)
        except ValueError:
            raise ValueError(f"Cargo artifact outside target directory: {filename}") from None
        check(len(relative.parts) in (2, 3) and relative.parent.name == "release"
              and relative.parts[0] != "linux-package" and path.name == filename,
              f"not a final Cargo release output: {filename}")
        validate_elf(path, arch, kinds == ("bin",))
        admitted.append(path)
    check(admitted[0].parent == admitted[1].parent,
          "Cargo desktop and web-view artifacts have different release directories")
    return admitted


def validate_elf(path, arch, executable):
    # Reuse the exact native Cargo header criteria for private optional
    # strip candidates; this is structural validation, not executable proof.
    check(not path.is_symlink() and stat.S_ISREG(path.stat().st_mode),
          f"not a regular Cargo artifact: {path.name}")
    if executable:
        check(os.access(path, os.X_OK), "Cargo desktop output is not executable")
    with path.open("rb") as file:
        header = file.read(64)
    check(len(header) == 64 and header[:7] == b"\x7fELF\x02\x01\x01"
          and int.from_bytes(header[18:20], "little") == MACHINES[arch]
          and int.from_bytes(header[16:18], "little")
          in ((2, 3) if executable else (3,))
          and int.from_bytes(header[20:24], "little") == 1,
          f"wrong native ELF architecture or type: {path.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path)
    parser.add_argument("--target-dir", type=Path)
    parser.add_argument("--arch", required=True, choices=MACHINES)
    parser.add_argument("--validate-elf", type=Path)
    parser.add_argument("--role", choices=("app", "webview"))
    args = parser.parse_args()
    try:
        if args.validate_elf is not None:
            check(args.role is not None and args.root is None and args.target_dir is None,
                  "invalid native ELF validation arguments")
            validate_elf(args.validate_elf, args.arch, args.role == "app")
            return 0
        check(args.root is not None and args.target_dir is not None and args.role is None,
              "Cargo artifact selection requires root and target directory")
        paths = select(sys.stdin, args.root, args.target_dir, args.arch)
        # The shell reads exactly two complete lines; do not emit a
        # partial answer or accept a newline introduced via a symlink.
        for path in paths:
            absolute(str(path))
        for path in paths:
            print(path)
    except (OSError, RuntimeError, ValueError) as error:
        print(f"Linux Cargo artifact admission refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
