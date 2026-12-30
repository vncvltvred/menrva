#!/usr/bin/env python3
"""Run exact workspace-built test binaries on separate serial Linux runners.

Core shards partition the complete libtest inventory (including ignored tests), not a
historical test list.  Every successful shard publishes an independently checked receipt.
Integration runners independently build and list all targets before assigning whole binaries.
Cargo still owns compilation, doctests and example builds.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
CARGO_TEST = ["cargo", "test", "--workspace", "--exclude", "menrva-web-view", "--locked"]
SHARDS = 4
INTEGRATION = ("integration-core", "integration-rest")
# Fixed from historical c254 elapsed-result profiling: 43.17/45.16/44.91/42.14 min
# estimated on four runners, not a measured prospective CI speedup. New tests hash normally.
SALT = b"menrva-core-ci-v1:22:"


class GateError(Exception):
    pass


def require(condition, message):
    if not condition:
        raise GateError(message)


def shard_of(name):
    # Five historical cohorts favored moving this passing case to core 0 in
    # retrospective core wall-time arithmetic. Actual future timings are unknown.
    # The former modes-open case and all other names retain their original hash.
    if name == "tests::panel_pictures_and_strokes_come_out_alike_where_copies_start_at_multiples_of_512_bytes":
        return 0
    return int.from_bytes(hashlib.sha256(SALT + name.encode()).digest()[:8], "big") % SHARDS


def workspace():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT
    ))
    members = set(metadata["workspace_members"])
    packages = [p for p in metadata["packages"] if p["id"] in members and p["name"] != "menrva-web-view"]
    require(len(packages) == len(members) - 1 and
            sum(p["name"] == "menrva-core" for p in packages) == 1,
            "workspace package selection changed")
    targets = {}
    for package in packages:
        for target in package["targets"]:
            kinds = set(target["kind"])
            kind = ("lib" if kinds & {"lib", "rlib", "cdylib", "staticlib", "dylib", "proc-macro"}
                    else next(iter(kinds)) if len(kinds) == 1 else "")
            # Explicitly fail closed for a new target kind or a test setting that would
            # change the default Cargo test target set. Do not silently drop it.
            if kind in ("lib", "bin"):
                require(target["test"], f"non-default unit target {package['name']}:{target['name']}")
                key = (package["id"], target["name"], target["src_path"])
                require(key not in targets, f"duplicate unit target {key}")
                targets[key] = (package, target)
            elif kind == "test":
                require(target["test"] and not target["doctest"], f"non-default integration target {target['name']}")
            elif kind == "example":
                require(not target["test"] and not target["doctest"], f"test-enabled example needs a shard {target['name']}")
            else:
                require(kind == "custom-build", f"unclassified target {package['name']}:{target['name']} {kinds}")
    require(targets, "no workspace unit targets")
    return metadata, targets


def build_units():
    metadata, expected = workspace()
    return build_targets(metadata, expected, ["--lib", "--bins"])


def build_targets(metadata, expected, selectors):
    result = subprocess.run(CARGO_TEST + selectors + ["--no-run", "--message-format=json"],
                            cwd=ROOT, stdout=subprocess.PIPE, text=True)
    events = [json.loads(line) for line in result.stdout.splitlines()]
    for event in events:
        if event["reason"] == "compiler-message":
            print(event["message"]["rendered"] or event["message"]["message"], flush=True)
    require(result.returncode == 0 and events and events[-1]["reason"] == "build-finished"
            and events[-1]["success"] is True and
            sum(e["reason"] == "build-finished" for e in events) == 1,
            "incomplete or unsuccessful Cargo build")
    artifacts = {}
    target_dir = Path(metadata["target_directory"]).resolve()
    link_dirs = []
    for event in events:
        if event["reason"] == "build-script-executed":
            # Cargo adds native search paths within the target directory to the
            # runtime loader path. Preserve that without admitting arbitrary paths.
            for linked in event["linked_paths"]:
                path = Path(linked.split("=", 1)[-1]).resolve()
                if path.is_dir() and path.is_relative_to(target_dir):
                    link_dirs.append(str(path))
        if event["reason"] != "compiler-artifact" or not event["profile"]["test"] or not event["executable"]:
            continue
        target = event["target"]
        key = (event["package_id"], target["name"], target["src_path"])
        require(key in expected and key not in artifacts, f"unexpected or duplicate test artifact {key}")
        package, wanted = expected[key]
        require(target == wanted and event["manifest_path"] == package["manifest_path"],
                f"test artifact metadata mismatch {key}")
        path = Path(event["executable"])
        require(path.is_absolute() and path.is_file() and os.access(path, os.X_OK)
                and path.resolve().is_relative_to(target_dir) and str(path) in event["filenames"],
                f"invalid test executable {path}")
        artifacts[key] = (package, event, path)
    require(artifacts.keys() == expected.keys(), "missing workspace test artifacts")
    # The exact child executable and package working directory are retained. These are the
    # Linux Cargo runtime search locations (including build-script link search and rust std).
    libdir = subprocess.check_output(["rustc", "--print", "target-libdir"], text=True, cwd=ROOT).strip()
    paths = link_dirs + [str(target_dir / "debug" / "deps"), str(target_dir / "debug"), libdir]
    paths += [x for x in os.environ.get("LD_LIBRARY_PATH", "").split(os.pathsep) if x]
    env = dict(os.environ, LD_LIBRARY_PATH=os.pathsep.join(dict.fromkeys(paths)))
    return sorted(artifacts.values(), key=lambda a: (a[0]["name"], a[1]["target"]["name"])), env


def unit_process(artifact, env, args):
    package, _, binary = artifact
    directory = Path(package["manifest_path"]).parent
    # Preserve strict inventory parsing. During execution, direct stderr writes
    # (e.g. GPU flight traces) can split a pretty status between its name and result.
    # Inherit stderr so diagnostics stay visible without entering the stdout parser.
    stderr = subprocess.STDOUT if "--list" in args else None
    return subprocess.Popen([str(binary), *args], cwd=directory,
                            env=dict(env, CARGO_MANIFEST_DIR=str(directory)), stdout=subprocess.PIPE,
                            stderr=stderr, text=True, bufsize=1)


def inventory(artifact, env, ignored=False):
    process = unit_process(artifact, env, ["--list", "--format", "terse", "--color", "never"]
                           + (["--ignored"] if ignored else []))
    output, _ = process.communicate()
    require(process.returncode == 0, f"test inventory failed:\n{output}")
    names = []
    for line in output.splitlines():
        match = re.fullmatch(r"(.+): test", line)
        require(match and not match[1].startswith("-"), f"unrecognized libtest inventory line: {line!r}")
        names.append(match[1])
    require(len(names) == len(set(names)), "duplicate libtest inventory name")
    return sorted(names)


STATUS_ROWS = re.compile(r"^test (.+?) \.\.\. (ok|FAILED|ignored(?:, .*)?)$", re.M)


def test_statuses(output, selected, ignored, total):
    """Require every selected test exactly once and the complete expected libtest summary."""
    # A failing test may print its child's separate libtest inventory/result in
    # the failure diagnostics. Parse only the outer status region and last summary.
    body = re.split(r"^failures:$|^test result:", output, maxsplit=1, flags=re.M)[0]
    headers = re.findall(r"^running (\d+) tests?$", body, re.M)
    require(headers == [str(len(selected))], f"wrong libtest count: {headers}")
    statuses = STATUS_ROWS.findall(body)
    # Rust libtest lists and selects bare names. Pretty mode decorates executed
    # #[should_panic] tests (including failures), but leaves ignored names bare.
    suffix = " - should panic"
    names = set(selected)
    require(not any(name + suffix in names for name in names), "ambiguous libtest panic label")
    normalized = {}
    for name, status in statuses:
        if name not in names and name.endswith(suffix):
            name = name.removesuffix(suffix)
            require(suffix not in name and status in ("ok", "FAILED"), "invalid libtest panic label")
        require(name in names and name not in normalized, "duplicate or foreign test result")
        normalized[name] = status.split(",", 1)[0]
    require(len(normalized) == len(selected), "missing test result")
    require({name for name, status in normalized.items() if status == "ignored"} == ignored,
            "ignored inventory changed")
    n_ignored = len(ignored)
    passed = sum(status == "ok" for status in normalized.values())
    failed = sum(status == "FAILED" for status in normalized.values())
    summaries = re.findall(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; "
                           r"(\d+) ignored; (\d+) measured; (\d+) filtered out;", output, re.M)
    expected = [("ok" if failed == 0 else "FAILED", str(passed), str(failed), str(n_ignored),
                 "0", str(total - len(selected)))]
    require(summaries[-1:] == expected and (failed != 0 or len(summaries) == 1),
            f"wrong libtest summary: {summaries}")
    return normalized


def run_unit(artifact, env, names, ignored, selected, exact):
    require(set(ignored) <= set(names), "foreign ignored name")
    output, code = run_harness(artifact, env, selected, exact)
    statuses = test_statuses(output, selected, set(selected) & set(ignored), len(names))
    return statuses, code


def run_harness(artifact, env, selected, exact):
    filters = ["--exact", *selected] if exact else []
    process = unit_process(artifact, env, ["--test-threads=1", "--color", "never", "--format", "pretty", *filters])
    print(f"Running {artifact[0]['name']}:{artifact[1]['target']['name']} ({len(selected)} cases)", flush=True)
    output = []
    for line in process.stdout:
        print(line, end="", flush=True)
        output.append(line)
    return "".join(output), process.wait()


def require_success(statuses, code):
    require(code == 0 and all(s in ("ok", "ignored") for s in statuses.values()),
            f"test failure (exit {code})")


def run_identity():
    identity = dict(commit=os.environ.get("GITHUB_SHA", ""), run_id=os.environ.get("GITHUB_RUN_ID", ""))
    require(identity["commit"] and identity["run_id"], "missing CI run identity")
    return identity


def write_receipt(path, record):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(record, sort_keys=True) + "\n")


def read_receipt(path):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs), f"duplicate JSON key in {path}")
        return obj

    record = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    require(isinstance(record, dict), f"invalid receipt object in {path}")
    return record


def core_inventory(artifacts, env):
    core = [a for a in artifacts if a[0]["name"] == "menrva-core" and a[1]["target"]["name"] == "menrva_core"]
    require(len(core) == 1, "missing exact core library test executable")
    artifact = core[0]
    names = inventory(artifact, env)
    ignored = inventory(artifact, env, ignored=True)
    require(names and set(ignored) <= set(names), "invalid core inventory")
    return artifact, dict(features=sorted(artifact[1]["features"]), inventory=names, ignored=ignored)


def core_shard(index, receipt):
    require(0 <= index < SHARDS, "invalid core shard")
    artifacts, env = build_units()
    artifact, listing = core_inventory(artifacts, env)
    names = listing["inventory"]
    selected = [n for n in names if shard_of(n) == index]
    require(selected, "empty core shard")
    statuses, code = run_unit(artifact, env, names, listing["ignored"], selected, exact=True)
    record = dict(shard=index, **run_identity(), exit_code=code, **listing, statuses=statuses)
    # Retain a complete red result too; the job and aggregate fail on it.
    write_receipt(receipt, record)
    require_success(statuses, code)
    print(f"Core shard {index}: checked {len(selected)} of {len(names)} names", flush=True)


def other_inventory_path():
    temp = Path(os.environ["RUNNER_TEMP"])
    require(temp.is_absolute(), "expected an absolute runner temp directory")
    return temp / "menrva-other-core-inventory.json"


def other_units():
    artifacts, env = build_units()
    # This runner already builds the core executable. List it independently
    # of all four partitions, without another Cargo invocation or core run.
    core, listing = core_inventory(artifacts, env)
    others = [a for a in artifacts if a is not core]
    require(others, "missing other unit targets")
    failures = []
    for artifact in others:
        try:
            names = inventory(artifact, env)
            ignored = inventory(artifact, env, ignored=True)
            statuses, code = run_unit(artifact, env, names, ignored, names, exact=False)
            require_success(statuses, code)
        except GateError as error:
            print(error, file=sys.stderr, flush=True)
            failures.append(artifact[0]["name"])
    require(not failures, f"other unit failures: {failures}")
    # Keep this local to the job until docs and examples have also succeeded.
    with other_inventory_path().open("x", encoding="utf-8") as stream:
        json.dump(dict(lane="other", **run_identity(), **listing), stream, sort_keys=True)


def integration_targets(metadata):
    expected = {}
    for package in metadata["packages"]:
        if package["id"] not in metadata["workspace_members"] or package["name"] == "menrva-web-view":
            continue
        for target in package["targets"]:
            if "test" not in target["kind"]:
                continue
            key = (package["id"], target["name"], target["src_path"])
            require(target["kind"] == ["test"] and target["test"] and not target["doctest"] and key not in expected,
                    f"invalid integration target {key}")
            expected[key] = package, target
    require(expected, "no integration targets")
    return expected


def integration_id(package, target):
    # Use checkout-relative paths across jobs. Package IDs and absolute paths
    # must already agree locally between Cargo metadata and compiler artifacts.
    return f"{package['name']}:{target['name']}", dict(
        package=package["name"], version=package["version"],
        manifest=Path(package["manifest_path"]).relative_to(ROOT).as_posix(),
        source=Path(target["src_path"]).relative_to(ROOT).as_posix(), target=target["name"])


def integration_lane(spec):
    # One consistently passing whole binary is assigned to core from the
    # engine/GPU lane; the latest terminal cohort had spare time there.
    # Other/new targets retain the package split, with no per-test filters.
    if spec["package"] == "menrva-gpu" and spec["target"] == "layers":
        return "integration-core"
    return "integration-core" if spec["package"] == "menrva-core" else "integration-rest"


def executable_stamp(path):
    info = path.stat()
    return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns


def integration_shard(lane, receipt):
    require(lane in INTEGRATION, "invalid integration lane")
    record = dict(lane=lane, **run_identity(), complete=False, listing={}, executed={}, errors=[])
    try:
        metadata, _ = workspace()
        expected = integration_targets(metadata)
        artifacts, env = build_targets(metadata, expected, ["--no-fail-fast", "--test", "*"])
        require(len({a[2].resolve() for a in artifacts}) == len(expected), "duplicate integration executable")
        for artifact in artifacts:
            package, event, binary = artifact
            key, spec = integration_id(package, event["target"])
            require(key not in record["listing"], f"ambiguous integration identity {key}")
            listing = dict(spec=spec, features=sorted(event["features"]), profile=event["profile"], binary=binary.name)
            record["listing"][key] = listing
            try:
                stamp = executable_stamp(binary)
                names = inventory(artifact, env)
                ignored = inventory(artifact, env, ignored=True)
                require(names and set(ignored) <= set(names), f"invalid integration inventory {key}")
                require(stamp == executable_stamp(binary), f"executable changed while listing {key}")
                listing.update(inventory=names, ignored=ignored)
                if integration_lane(spec) != lane:
                    continue
                # Record the exact local executable. Separate native builds may
                # have different bytes. Compare the logical Cargo identities below.
                with binary.open("rb") as stream:
                    digest = hashlib.file_digest(stream, "sha256").hexdigest()
                result = dict(binary=binary.name, sha256=digest)
                record["executed"][key] = result
                output, code = run_harness(artifact, env, names, exact=False)
                result["exit_code"] = code
                try:
                    result["statuses"] = test_statuses(output, names, set(ignored), len(names))
                except GateError:
                    # On abort retain completed outer rows as diagnostics only.
                    prefix = re.split(r"^failures:$|^test result:", output, maxsplit=1, flags=re.M)[0]
                    result["partial_rows"] = STATUS_ROWS.findall(prefix)
                    raise
                require(stamp == executable_stamp(binary), f"executable changed while running {key}")
                require_success(result["statuses"], code)
            except (GateError, OSError, ValueError, subprocess.SubprocessError) as exc:
                # Preserve full red statuses or an incomplete record on abort.
                # As with --no-fail-fast, the remaining targets must still run.
                record["errors"].append(key)
                print(f"{key}: {exc}", file=sys.stderr, flush=True)
        require(record["executed"] and not record["errors"], f"integration failures: {record['errors']}")
        record["complete"] = True
    finally:
        write_receipt(receipt, record)


def verify_integrations(directory):
    # Do not trust agreement on an accidentally truncated set of targets.
    metadata, _ = workspace()
    targets = integration_targets(metadata)
    specs = dict(integration_id(*item) for item in targets.values())
    require(len(specs) == len(targets), "ambiguous integration targets")
    require({p.name for p in directory.glob("integration-*.json")} == {f"{lane}.json" for lane in INTEGRATION},
            "missing or extra integration receipt")
    identity = run_identity()
    first = None
    seen = set()
    for lane in INTEGRATION:
        record = read_receipt(directory / f"{lane}.json")
        require(record["lane"] == lane and all(record[k] == v for k, v in identity.items())
                and record["complete"] is True and record["errors"] == [], f"incomplete or stale {lane}")
        listing = record["listing"]
        require(isinstance(listing, dict) and set(listing) == set(specs), "integration target mismatch")
        if first is None:
            first = listing
        require(first == listing, "integration builds or inventories disagree")
        assigned = {key for key, spec in specs.items() if integration_lane(spec) == lane}
        executed = record["executed"]
        require(assigned and isinstance(executed, dict) and set(executed) == assigned and not seen & assigned,
                f"incomplete or duplicate assignment in {lane}")
        for key in assigned:
            item, result = listing[key], executed[key]
            names, ignored = item["inventory"], item["ignored"]
            require(item["spec"] == specs[key] and item["profile"]["test"] is True
                    and item["features"] == sorted(set(item["features"]))
                    and names and names == sorted(set(names)) and ignored == sorted(set(ignored))
                    and set(ignored) <= set(names), f"wrong target or inventory for {key}")
            require(set(result) == {"binary", "sha256", "exit_code", "statuses"}
                    and item["binary"] and result["binary"] == item["binary"]
                    and re.fullmatch("[0-9a-f]{64}", result["sha256"])
                    and type(result["exit_code"]) is int and result["exit_code"] == 0
                    and result["statuses"] == {n: "ignored" if n in ignored else "ok" for n in names},
                    f"wrong artifact or failed integration result for {key}")
        seen.update(assigned)
    require(seen == set(specs), "integration target coverage gap")
    # Only the revalidated pair may supply the original aggregate lane marker.
    path = directory / "lane-integration.json"
    require(not path.exists(), "unexpected pre-existing integration marker")
    complete_lane("integration", path)
    print(f"Verified all {len(seen)} integration targets exactly once.")


def complete_lane(lane, receipt):
    record = dict(lane=lane, **run_identity())
    if lane == "other":
        staged = read_receipt(other_inventory_path())
        require(all(staged.get(k) == v for k, v in record.items()), "stale other-unit inventory")
        record.update({k: staged[k] for k in ("features", "inventory", "ignored")})
    write_receipt(receipt, record)


def verify_receipts(directory):
    records = []
    for index in range(SHARDS):
        path = directory / f"core-{index}.json"
        record = read_receipt(path)
        require(record["shard"] == index, f"wrong shard identity {path}")
        records.append(record)
    require({p.name for p in directory.glob("core-*.json")} == {f"core-{i}.json" for i in range(SHARDS)},
            "extra or missing core receipts")
    first = records[0]
    names, ignored = first["inventory"], first["ignored"]
    require(names and names == sorted(set(names)) and ignored == sorted(set(ignored))
            and set(ignored) <= set(names), "invalid shared core inventory")
    identity = run_identity()
    require(all(first[k] == v for k, v in identity.items()), "receipt run or commit mismatch")
    seen = set()
    for index, record in enumerate(records):
        require(all(record[k] == first[k] for k in ("commit", "run_id", "features", "inventory", "ignored")),
                "core shards disagree on build identity or inventory")
        assigned = {n for n in names if shard_of(n) == index}
        statuses = record["statuses"]
        require(record["exit_code"] == 0 and assigned and set(statuses) == assigned and not (assigned & seen)
                and all(status == ("ignored" if name in ignored else "ok") for name, status in statuses.items()),
                f"incomplete, duplicate or failed core shard {index}")
        seen |= assigned
    require(seen == set(names), "core coverage gap")
    lanes = ("other", "integration")
    require({p.name for p in directory.glob("lane-*.json")} == {f"lane-{lane}.json" for lane in lanes},
            "missing or extra non-core lane receipt")
    for lane in lanes:
        record = read_receipt(directory / f"lane-{lane}.json")
        expected = dict(lane=lane, **identity)
        if lane == "other":
            # The four shards already agree. An omission shared by all four
            # must still disagree with the unpartitioned executable listing.
            expected.update(features=first["features"], inventory=names, ignored=ignored)
        require(record == expected, f"wrong run, identity or inventory for {lane} lane")
    print(f"All {SHARDS} core shards cover {len(names)} names exactly once ({len(ignored)} ignored); "
          "both other test lanes completed.")


def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="mode", required=True)
    core = sub.add_parser("core")
    core.add_argument("index", type=int)
    core.add_argument("receipt", type=Path)
    sub.add_parser("other-units")
    complete = sub.add_parser("complete-lane")
    complete.add_argument("lane", choices=("other",))
    complete.add_argument("receipt", type=Path)
    integration = sub.add_parser("integration")
    integration.add_argument("lane", choices=INTEGRATION)
    integration.add_argument("receipt", type=Path)
    verify = sub.add_parser("verify")
    verify.add_argument("directory", type=Path)
    args = parser.parse_args()
    if args.mode == "verify":
        verify_integrations(args.directory)
        verify_receipts(args.directory)
    elif args.mode == "complete-lane":
        complete_lane(args.lane, args.receipt)
    else:
        require(os.environ.get("WGPU_BACKEND") == "vulkan" and
                os.environ.get("PROCRAFT_REQUIRE_SOFTWARE_VULKAN") == "1" and
                os.environ.get("RUST_TEST_THREADS") == "1", "expected serial software Vulkan runner")
        if args.mode == "core":
            core_shard(args.index, args.receipt)
        elif args.mode == "integration":
            integration_shard(args.lane, args.receipt)
        else:
            other_units()


if __name__ == "__main__":
    try:
        main()
    except (GateError, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        raise SystemExit(f"Rust test shard gate failed: {error}") from error
