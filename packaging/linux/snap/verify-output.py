#!/usr/bin/env python3
"""Qualify the actual packed Snap identity and local installed revision."""
import argparse
import json
import re
import sys

import yaml

NAME = "menrva"
ARCHES = {"x86_64": "amd64", "aarch64": "arm64"}
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-(?:beta|rc)(?:\.[0-9]+)?)?\Z")
LOCAL_REVISION = re.compile(r"x[1-9][0-9]*\Z")


class UniqueLoader(yaml.SafeLoader):
    def construct_mapping(self, node, deep=False):
        mapping = {}
        for key_node, value_node in node.value:
            key = self.construct_object(key_node, deep=deep)
            if key in mapping:
                raise ValueError(f"duplicate packed Snap metadata key: {key}")
            mapping[key] = self.construct_object(value_node, deep=deep)
        return mapping


def check(condition, message):
    if not condition:
        raise ValueError(message)


def packed(data, version, arch):
    check(VERSION.fullmatch(version) is not None and arch in ARCHES,
          "invalid expected Snap release identity")
    info = yaml.load(data, Loader=UniqueLoader)
    check(isinstance(info, dict), "packed Snap metadata must be a mapping")
    for key, value in {
        "name": NAME, "version": version, "architectures": [ARCHES[arch]],
        "base": "core24", "confinement": "strict", "grade": "devel",
    }.items():
        check(info.get(key) == value, f"unexpected packed Snap {key}")
    check(info.get("type", "app") == "app", "unexpected packed Snap type")
    apps = info.get("apps")
    check(isinstance(apps, dict) and set(apps) == {NAME},
          "unexpected packed Snap applications")
    app = apps[NAME]
    check(isinstance(app, dict) and app.get("command") == "bin/menrva",
          "wrong packed Snap application command")
    # snapd applies application-specific values over the global environment.
    # An explicit empty application value is an override, not a fallback.
    global_env = info.get("environment", {})
    local_env = app.get("environment", {})
    check(isinstance(global_env, dict) and isinstance(local_env, dict),
          "malformed packed Snap environment")
    key = "MENRVA_WINDOW_FLAVOUR"
    check(local_env.get(key, global_env.get(key)) == "snap",
          "wrong packed Snap window identity")


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        check(key not in result, f"duplicate snapd response field: {key}")
        result[key] = value
    return result


def local_revisions(data):
    response = json.loads(data, object_pairs_hook=unique_object)
    check(isinstance(response, dict) and response.get("type") == "sync"
          and response.get("status-code") == 200,
          "snapd did not return a successful synchronous response")
    result = response.get("result")
    check(isinstance(result, list), "invalid snapd local revisions response")
    return result


def active(revisions, version):
    check(VERSION.fullmatch(version) is not None, "invalid expected Snap version")
    check(len(revisions) == 1 and isinstance(revisions[0], dict),
          "expected a single newly installed Menrva revision")
    info = revisions[0]
    for key, value in {
        "name": NAME, "version": version, "status": "active",
        "type": "app", "confinement": "strict",
    }.items():
        check(info.get(key) == value, f"unexpected installed Snap {key}")
    check(info.get("id", "") == "", "installed Snap is not unsigned and local")
    for flag in ("devmode", "jailmode", "trymode"):
        # snapd may omit false flags.
        check(info.get(flag, False) is False, f"unexpected installed Snap {flag}")
    check(info.get("broken", "") == "", "installed Snap is broken")
    revision = info.get("revision")
    check(isinstance(revision, str) and LOCAL_REVISION.fullmatch(revision),
          "invalid local Snap revision")
    check(info.get("mounted-from") == f"/var/lib/snapd/snaps/{NAME}_{revision}.snap",
          "unexpected installed Snap backing file")
    apps = info.get("apps")
    check(isinstance(apps, list) and len(apps) == 1
          and isinstance(apps[0], dict) and apps[0].get("name") == NAME,
          "unexpected installed Snap applications")
    return revision


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    metadata = commands.add_parser("packed")
    metadata.add_argument("version")
    metadata.add_argument("arch", choices=ARCHES)
    commands.add_parser("absent")
    installed = commands.add_parser("active")
    installed.add_argument("version")
    args = parser.parse_args()
    try:
        data = sys.stdin.buffer.read()
        if args.command == "packed":
            packed(data, args.version, args.arch)
        else:
            revisions = local_revisions(data)
            if args.command == "absent":
                check(not revisions, "Menrva already has a local Snap revision")
            else:
                print(active(revisions, args.version))
    except (ValueError, TypeError, yaml.YAMLError) as error:
        print(f"Snap qualification refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
