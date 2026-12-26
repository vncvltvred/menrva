#!/usr/bin/env python3
"""Fail-closed helpers for the native Menrva Mini simulator qualification."""
import json
import pathlib
import re
import sys


def choose_device(payload):
    choices = []
    for runtime, devices in payload["devices"].items():
        match = re.fullmatch(r"com\.apple\.CoreSimulator\.SimRuntime\.iOS-(\d+(?:-\d+)*)", runtime)
        if not match:
            continue
        version = tuple(map(int, match.group(1).split("-")))
        if version < (17,):
            continue
        for device in devices:
            name = device.get("name", "")
            uuid = device.get("udid", "")
            if not (device.get("isAvailable") is True and name.startswith("iPhone ")
                    and re.fullmatch(r"[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}", uuid)):
                continue
            # A compact/normal phone exercises narrower controls than a Max/Plus. Prefer a
            # supported compact phone on the newest available runtime, then stable name/UUID.
            rank = 2 if ("SE" in name or " mini" in name) else 0 if ("Max" in name or "Plus" in name) else 1
            choices.append((version, rank, name, uuid, device))
    if not choices:
        raise ValueError("No available iPhone simulator on a supported iOS runtime")
    # Descending runtime and compactness, then lexically stable name and UUID.
    best_version = max(c[0] for c in choices)
    choices = [c for c in choices if c[0] == best_version]
    best_rank = max(c[1] for c in choices)
    selected = min((c for c in choices if c[1] == best_rank), key=lambda c: (c[2], c[3]))
    return selected[-1]


def source_cases(root):
    root = pathlib.Path(root)
    groups = {}
    for kind, candidates in (("hosted", ("PocketTests", "MiniTests")),
                             ("ui", ("PocketUITests", "MiniUITests"))):
        actual = [root / "ios" / d for d in candidates if (root / "ios" / d).is_dir()]
        if len(actual) != 1:
            raise ValueError(f"Expected one {kind} test source root, found {actual}")
        cases = set()
        for file in sorted(actual[0].rglob("*.swift")):
            text = file.read_text(encoding="utf-8")
            classes = list(re.finditer(r"(?m)^\s*(?:final\s+)?class\s+(\w+)\s*:\s*XCTestCase\b", text))
            for i, match in enumerate(classes):
                end = classes[i + 1].start() if i + 1 < len(classes) else len(text)
                for method in re.findall(r"(?m)^\s*func\s+(test\w+)\s*\(", text[match.end():end]):
                    case = (match.group(1), method)
                    if case in cases:
                        raise ValueError(f"Duplicate source test case {case}")
                    cases.add(case)
        if not cases:
            raise ValueError(f"No XCTest methods in {kind} source")
        groups[kind] = cases
    if groups["hosted"] & groups["ui"]:
        raise ValueError("Duplicate hosted/UI test identity")
    return groups


def verify_results(groups, payload):
    expected = set().union(*groups.values())
    classes = {case[0] for case in expected}
    seen = {}
    failures = []

    def walk(node, ancestry=()):
        if isinstance(node, list):
            for child in node:
                walk(child, ancestry)
            return
        if not isinstance(node, dict):
            return
        values = tuple(str(node.get(key, "")) for key in ("name", "nodeIdentifier", "nodeIdentifierURL"))
        next_ancestry = ancestry + values
        if node.get("nodeType") == "Test Case":
            # The Xcode 16+ result tree may include target-qualified or bare class/method
            # identifiers. Match exact tokens, not substrings or app-produced marker text.
            tokens = set(re.findall(r"\w+", "/".join(next_ancestry)))
            matching_classes = classes.intersection(tokens)
            matches = {case for case in expected if case[0] in matching_classes and case[1] in tokens}
            result = str(node.get("result", "")).strip().lower()
            if result != "passed":
                failures.append((values, result or "no native test result"))
            if len(matches) == 1:
                match, = matches
                seen.setdefault(match, []).append(result)
            elif len(matches) > 1:
                failures.append((values, "ambiguous result identity"))
        for child in node.values():
            if isinstance(child, (dict, list)):
                walk(child, next_ancestry)

    walk(payload)
    missing = expected - seen.keys()
    if missing or failures:
        raise ValueError(f"Missing native cases: {sorted(missing)}; unsuccessful native cases: {failures}")
    return {kind: sum(1 for case in cases if seen[case] and all(r == "passed" for r in seen[case]))
            for kind, cases in groups.items()}


def main():
    try:
        verb = sys.argv[1]
        if verb == "select" and len(sys.argv) == 3:
            selected = choose_device(json.loads(pathlib.Path(sys.argv[2]).read_text()))
            print(selected["udid"])
        elif verb == "verify" and len(sys.argv) == 4:
            groups = source_cases(sys.argv[2])
            numbers = verify_results(groups, json.loads(pathlib.Path(sys.argv[3]).read_text()))
            if any(numbers[kind] != len(cases) for kind, cases in groups.items()):
                raise ValueError("Native case count mismatch")
            print(f"Native Mini simulator qualification: {numbers['hosted']} hosted and {numbers['ui']} UI cases passed")
        else:
            raise ValueError("Usage: mini-test-tools.py select devices.json | verify ROOT result-tests.json")
    except (ValueError, KeyError, OSError, IndexError, TypeError) as error:
        raise SystemExit(f"Mini qualification failed: {error}") from error


if __name__ == "__main__":
    main()
