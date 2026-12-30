#!/usr/bin/env python3
"""Small deterministic tests for the CI core coverage gate, independent of native GPU work."""
import copy
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from ci_rust_shards import (
    GateError, SHARDS, complete_lane, other_inventory_path, other_units, shard_of,
    test_statuses, verify_receipts,
)


class ShardGateTest(unittest.TestCase):
    def test_partition_includes_new_names_once(self):
        names = [f"module::case_{i}" for i in range(1000)] + ["new::future_test"]
        assigned = [{n for n in names if shard_of(n) == i} for i in range(SHARDS)]
        self.assertEqual(set.union(*assigned), set(names))
        self.assertEqual(sum(map(len, assigned)), len(names))
        self.assertTrue(all(assigned))

    def test_single_named_override_preserves_original_partition(self):
        moved = "tests::panel_pictures_and_strokes_come_out_alike_where_copies_start_at_multiples_of_512_bytes"
        renamed = moved + "_renamed"
        near_matches = [renamed, moved + "2", "prefix::" + moved]
        former = "modes_open_tests::work_under_an_open_mode_keeps_what_the_mode_made"
        ordinary = [f"module::case_{i}" for i in range(1000)] + near_matches + [former]

        def old_shard(name):
            return int.from_bytes(hashlib.sha256(b"menrva-core-ci-v1:22:" + name.encode()).digest()[:8], "big") % 4

        self.assertEqual(SHARDS, 4)
        self.assertEqual(old_shard(moved), 2)
        self.assertEqual(shard_of(moved), 0)
        self.assertTrue(all(old_shard(name) != 0 for name in near_matches))
        self.assertEqual(old_shard(former), 2)
        self.assertEqual(shard_of(former), 2)
        for name in ordinary:
            self.assertEqual(shard_of(name), old_shard(name))
        for names in (ordinary, ordinary + [moved]):
            assigned = [{n for n in names if shard_of(n) == i} for i in range(SHARDS)]
            self.assertEqual(set.union(*assigned), set(names))
            self.assertEqual(sum(map(len, assigned)), len(names))
            self.assertTrue(all(assigned))
            ignored = set(ordinary[::7]) | ({moved} if moved in names else set())
            self.assertEqual(set.union(*(part & ignored for part in assigned)), ignored)
            self.assertEqual(sum(len(part & ignored) for part in assigned), len(ignored))

    def test_complete_statuses_include_ignored(self):
        output = ("running 2 tests\ntest a ... ok\ntest b ... ignored, expected\n"
                  "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 4 filtered out; finished in 0.1s\n")
        self.assertEqual(test_statuses(output, ["a", "b"], {"b"}, 6), {"a": "ok", "b": "ignored"})
        for changed in (
            output.replace("test b ... ignored, expected", "test a ... ignored, expected"),
            output.replace("test b ... ignored, expected", "test b ... ok"),
            output.replace("test b ... ignored, expected\n", ""),
            output.replace("4 filtered out", "3 filtered out"),
            output.replace("running 2 tests", "running 0 tests"),
        ):
            with self.subTest(changed=changed), self.assertRaises(GateError):
                test_statuses(changed, ["a", "b"], {"b"}, 6)

    def test_gpu_trace_cannot_split_or_supply_a_pretty_result(self):
        import sys
        from ci_rust_shards import require_success, unit_process

        name = "sent::tests::flight_trace_rows_keep_guarded_and_free_samples_distinct"
        row = f"test {name} ... "
        trace = ("FLIGHT TRACE trace fixture guarded=true MarkerRegister: calls=2 total_ms=9.000 "
                 "max_ms=7.000 jobs_ge_5ms=1 max_at=crates/gpu/src/sent.rs:1009\n")
        summary = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"

        def replay(prefix, diagnostic, result, code=0):
            # Write to real file descriptors in the same order as the hosted GPU fixture.
            writes = [(1, "running 1 test\n" + prefix), (2, diagnostic), (1, result + "\n" + summary)]
            child = "import os\n" + "".join(f"os.write({fd}, {part.encode()!r})\n" for fd, part in writes)
            artifact = ({"manifest_path": __file__}, {}, sys.executable)
            process = unit_process(artifact, os.environ, ["-c", child + f"raise SystemExit({code})"])
            output, _ = process.communicate()
            return test_statuses(output, [name], set(), 1), process.returncode

        statuses, code = replay(row, trace, "ok")
        self.assertEqual(statuses, {name: "ok"})
        require_success(statuses, code)
        with self.assertRaisesRegex(GateError, "missing test result"):
            replay(row, "ok\n", "")
        with self.assertRaisesRegex(GateError, "missing test result"):
            replay(row + trace, "", "ok")
        with self.assertRaisesRegex(GateError, "exit 7"):
            require_success(*replay(row, trace, "ok", 7))

    def test_real_libtest_panic_inventory_and_results(self):
        import subprocess
        from ci_rust_shards import inventory, require_success

        source = """
#[test]
fn plain() { assert_eq!(u16::from_be_bytes([1, 2]), 258); }
#[test]
#[should_panic(expected = "expected witness")]
fn expected() { panic!("expected witness"); }
#[test]
#[ignore = "negative control"]
#[should_panic(expected = "required text")]
fn ignored_expected() { panic!("wrong text"); }
"""
        with tempfile.TemporaryDirectory() as temporary:
            binary = Path(temporary) / "panic_labels"
            subprocess.run(["rustc", "--edition=2024", "--test", "--crate-name", "panic_labels",
                            "-", "-o", binary], input=source, text=True, check=True)
            artifact = ({"manifest_path": binary.parent / "Cargo.toml"}, {}, binary)
            names = inventory(artifact, os.environ)
            ignored = set(inventory(artifact, os.environ, ignored=True))
            self.assertEqual(names, ["expected", "ignored_expected", "plain"])
            self.assertEqual(ignored, {"ignored_expected"})

            def pretty(*filters):
                return subprocess.run([binary, "--test-threads=1", "--color", "never",
                                       "--format", "pretty", "--exact", *filters],
                                      stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

            run = pretty(*names)
            self.assertEqual(run.returncode, 0, run.stdout)
            self.assertIn("test expected - should panic ... ok\n", run.stdout)
            self.assertIn("test ignored_expected ... ignored, negative control\n", run.stdout)
            self.assertEqual(test_statuses(run.stdout, names, ignored, len(names)),
                             {"expected": "ok", "ignored_expected": "ignored", "plain": "ok"})
            miss = pretty("expected - should panic")
            self.assertEqual(miss.returncode, 0, miss.stdout)
            self.assertIn("running 0 tests\n", miss.stdout)
            with self.assertRaises(GateError):
                test_statuses(miss.stdout, ["expected"], set(), len(names))

            wrong = pretty("--ignored", "ignored_expected")
            self.assertNotEqual(wrong.returncode, 0)
            self.assertIn("test ignored_expected - should panic ... FAILED\n", wrong.stdout)
            statuses = test_statuses(wrong.stdout, ["ignored_expected"], set(), len(names))
            self.assertEqual(statuses, {"ignored_expected": "FAILED"})
            for code in (wrong.returncode, 0):
                with self.assertRaises(GateError):
                    require_success(statuses, code)

    def test_panic_labels_must_be_unambiguous(self):
        label = "case - should panic"
        output = (f"running 2 tests\ntest {label} ... ok\ntest other ... ok\n"
                  "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.1s\n")
        self.assertEqual(test_statuses(output, [label, "other"], set(), 2), {label: "ok", "other": "ok"})
        for changed, selected in (
            (output.replace(label, "foreign - should panic"), ["case", "other"]),
            (output.replace(label, label + " - should panic"), [label, "other"]),
            (output.replace("test other", "test case"), ["case", "other"]),
            (output.replace("test other", "test case"), ["case", label]),
            (output.replace(label, "case - should panic now"), ["case", "other"]),
            (output.replace(f"test {label} ... ok", "thread 'case' panicked"), ["case", "other"]),
            (output.replace("2 passed", "1 passed"), ["case", "other"]),
        ):
            with self.subTest(changed=changed, selected=selected), self.assertRaises(GateError):
                test_statuses(changed, selected, set(), 2)
        ignored = output.replace("... ok", "... ignored, reason", 1).replace("2 passed", "1 passed")
        with self.assertRaises(GateError):
            test_statuses(ignored.replace("0 ignored", "1 ignored"), ["case", "other"], {"case"}, 2)

    def test_red_case_is_not_relabelled_success(self):
        output = ("running 1 test\ntest a ... FAILED\nfailures:\n"
                  "running 1 test\ntest child ... FAILED\n"
                  "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
                  "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.1s\n")
        self.assertEqual(test_statuses(output, ["a"], set(), 1), {"a": "FAILED"})

    def test_other_lists_core_from_one_build_and_only_publishes_at_completion(self):
        core = ({"name": "menrva-core"}, {"target": {"name": "menrva_core"}, "features": ["z", "a"]}, None)
        other = ({"name": "other"}, {}, None)
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {
            "RUNNER_TEMP": temporary, "GITHUB_SHA": "source", "GITHUB_RUN_ID": "run",
        }):
            receipt = Path(temporary) / "lane-other.json"
            with self.assertRaises(FileNotFoundError):
                complete_lane("other", receipt)
            with patch("ci_rust_shards.build_units", return_value=([core, other], {})) as build, \
                    patch("ci_rust_shards.inventory", side_effect=[["a", "b"], ["b"], ["c"], []]) as listed, \
                    patch("ci_rust_shards.run_unit", return_value=({"c": "ok"}, 0)) as ran:
                other_units()
                build.assert_called_once_with()
                self.assertEqual([c.args[0] for c in listed.call_args_list], [core, core, other, other])
                self.assertTrue(listed.call_args_list[1].kwargs["ignored"])
                ran.assert_called_once_with(other, {}, ["c"], [], ["c"], exact=False)
            self.assertFalse(receipt.exists())
            with patch.dict(os.environ, {"GITHUB_RUN_ID": "new-run"}), self.assertRaisesRegex(GateError, "stale"):
                complete_lane("other", receipt)
            self.assertFalse(receipt.exists())
            complete_lane("other", receipt)
            expected = dict(lane="other", commit="source", run_id="run", features=["a", "z"],
                            inventory=["a", "b"], ignored=["b"])
            self.assertEqual(json.loads(receipt.read_text()), expected)
            self.assertEqual(json.loads(other_inventory_path().read_text()), expected)

    def test_integration_requires_each_target_and_its_actual_statuses(self):
        import ci_rust_shards as gate

        packages = []
        for name in ("menrva-core", "menrva-gpu", "menrva-web-view"):
            base = gate.ROOT / name
            target = dict(kind=["test"], name="same_name", src_path=str(base / "tests/same_name.rs"),
                          test=True, doctest=False)
            targets = [target]
            if name == "menrva-gpu":
                targets.append(dict(target, name="layers", src_path=str(base / "tests/layers.rs")))
            packages.append(dict(name=name, id=name, version="1", manifest_path=str(base / "Cargo.toml"), targets=targets))
        metadata = dict(packages=packages, workspace_members=[p["id"] for p in packages])
        listing = {}
        for package in packages[:2]:
            for target in package["targets"]:
                key, spec = gate.integration_id(package, target)
                listing[key] = dict(spec=spec, features=["enabled"], profile=dict(test=True),
                                    binary="test-" + package["name"] + "-" + target["name"],
                                    inventory=["case", "slow"], ignored=["slow"])
        records = {lane: dict(lane=lane, complete=True, errors=[], commit="source", run_id="run",
                              listing=copy.deepcopy(listing), executed={}) for lane in gate.INTEGRATION}
        assignments = {"menrva-core:same_name": "integration-core",
                       "menrva-gpu:same_name": "integration-rest", "menrva-gpu:layers": "integration-core"}
        for key, lane in assignments.items():
            self.assertEqual(gate.integration_lane(listing[key]["spec"]), lane)
            result = dict(binary=listing[key]["binary"], sha256="a" * 64, exit_code=0, statuses=dict(case="ok", slow="ignored"))
            records[lane]["executed"][key] = result
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, GITHUB_SHA="source", GITHUB_RUN_ID="run"), \
                patch.object(gate, "workspace", return_value=(metadata, {})):
            directory = Path(temporary)

            def write(items):
                for lane, record in items.items():
                    (directory / f"{lane}.json").write_text(json.dumps(record))

            marker = directory / "lane-integration.json"
            for mutation in ("target", "duplicate", "missing", "case", "failed", "ignored", "features", "artifact",
                             "exit", "stale", "incomplete", "all-omit"):
                changed = copy.deepcopy(records)
                core, rest = changed.values()
                key = next(iter(core["executed"]))
                result = core["executed"][key]
                if mutation == "target":
                    del rest["listing"][key]
                elif mutation == "duplicate":
                    rest["executed"][key] = result
                elif mutation == "missing":
                    del core["executed"][key]
                elif mutation == "case":
                    del result["statuses"]["case"]
                elif mutation == "failed":
                    result["statuses"]["case"] = "FAILED"
                elif mutation == "ignored":
                    result["statuses"]["slow"] = "ok"
                elif mutation == "features":
                    rest["listing"][key]["features"] = []
                elif mutation == "artifact":
                    result["binary"] = "wrong-test"
                elif mutation == "exit":
                    result["exit_code"] = 101
                elif mutation == "stale":
                    core["run_id"] = "old"
                elif mutation == "incomplete":
                    rest["complete"] = False
                else:
                    for record in changed.values():
                        del record["listing"][key]
                        record["executed"].pop(key, None)
                write(changed)
                with self.subTest(mutation=mutation), self.assertRaises(GateError):
                    gate.verify_integrations(directory)
                self.assertFalse(marker.exists())
            moved = "menrva-gpu:layers"
            for mutation in ("old-placement", "duplicate-moved", "missing-moved", "ignored-moved", "failed-moved"):
                changed = copy.deepcopy(records)
                core, rest = changed.values()
                if mutation in ("old-placement", "missing-moved"):
                    result = core["executed"].pop(moved)
                    if mutation == "old-placement":
                        rest["executed"][moved] = result
                elif mutation == "duplicate-moved":
                    rest["executed"][moved] = copy.deepcopy(core["executed"][moved])
                elif mutation == "ignored-moved":
                    core["executed"][moved]["statuses"]["case"] = "ignored"
                elif mutation == "failed-moved":
                    core["executed"][moved]["statuses"]["case"] = "FAILED"
                write(changed)
                with self.subTest(mutation=mutation), self.assertRaises(GateError):
                    gate.verify_integrations(directory)
                self.assertFalse(marker.exists())
            write(records)
            gate.verify_integrations(directory)
            self.assertEqual(json.loads(marker.read_text()), dict(lane="integration", commit="source", run_id="run"))

    def test_named_integration_override_is_exact(self):
        import ci_rust_shards as gate

        self.assertEqual(gate.integration_lane({"package": "menrva-gpu", "target": "layers"}), "integration-core")
        for package, target in [("menrva-gpu", "layers_renamed"), ("menrva-gpu", "layers2"),
                                ("menrva-engine", "layers"), ("menrva-gpu-new", "layers")]:
            self.assertEqual(gate.integration_lane({"package": package, "target": target}), "integration-rest")
        self.assertEqual(gate.integration_lane({"package": "menrva-core", "target": "new_test"}), "integration-core")

    def test_receipts_require_same_inventory_identity_and_exact_assignment(self):
        moved = "tests::panel_pictures_and_strokes_come_out_alike_where_copies_start_at_multiples_of_512_bytes"
        names = sorted(f"module::case_{i}" for i in range(40))
        ignored = names[::7]
        omitted = names[1]
        former = "modes_open_tests::work_under_an_open_mode_keeps_what_the_mode_made"
        names = sorted([*names, moved, former])
        records = [dict(shard=i, commit="source", run_id="run", exit_code=0, features=["actual"], inventory=names, ignored=ignored,
                        statuses={n: "ignored" if n in ignored else "ok" for n in names if shard_of(n) == i})
                   for i in range(SHARDS)]
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {"GITHUB_SHA": "source", "GITHUB_RUN_ID": "run"}):
            directory = Path(temporary)

            def write(items):
                for i, item in enumerate(items):
                    (directory / f"core-{i}.json").write_text(json.dumps(item))

            write(records)
            other = directory / "lane-other.json"
            witness = dict(lane="other", commit="source", run_id="run", features=["actual"],
                           inventory=names, ignored=ignored)
            other.write_text(json.dumps(witness))
            complete_lane("integration", directory / "lane-integration.json")
            with patch.dict(os.environ, {"GITHUB_RUN_ATTEMPT": "2"}):
                verify_receipts(directory)

            self.assertEqual(records[0]["statuses"][moved], "ok")
            self.assertNotIn(moved, records[2]["statuses"])
            self.assertEqual(records[2]["statuses"][former], "ok")
            self.assertNotIn(former, records[1]["statuses"])
            for mutation in ("old-placement", "duplicate-moved", "missing-moved", "ignored-moved", "failed-moved"):
                changed = copy.deepcopy(records)
                if mutation in ("old-placement", "missing-moved"):
                    del changed[0]["statuses"][moved]
                if mutation in ("old-placement", "duplicate-moved"):
                    changed[2]["statuses"][moved] = "ok"
                if mutation == "ignored-moved":
                    changed[0]["statuses"][moved] = "ignored"
                if mutation == "failed-moved":
                    changed[0]["statuses"][moved] = "FAILED"
                write(changed)
                with self.subTest(mutation=mutation), self.assertRaisesRegex(GateError, "core shard"):
                    verify_receipts(directory)
            changed = copy.deepcopy(records)
            changed[1]["statuses"][former] = changed[2]["statuses"].pop(former)
            write(changed)
            with self.assertRaisesRegex(GateError, "core shard"):
                verify_receipts(directory)
            write(records)
            verify_receipts(directory)

            # Every shard agrees and remains locally complete after losing this test.
            changed = copy.deepcopy(records)
            for record in changed:
                record["inventory"] = [n for n in names if n != omitted]
                record["statuses"].pop(omitted, None)
            write(changed)
            with self.assertRaisesRegex(GateError, "inventory for other"):
                verify_receipts(directory)
            write(records)
            for field in ("features", "ignored", "inventory"):
                other.write_text(json.dumps({**witness, field: []}))
                with self.assertRaisesRegex(GateError, "inventory for other"):
                    verify_receipts(directory)
            other.write_text('{"run_id":"old",' + json.dumps(witness)[1:])
            with self.assertRaisesRegex(GateError, "duplicate JSON key"):
                verify_receipts(directory)
            other.write_text(json.dumps(witness))
            key = next(iter(records[0]["statuses"]))
            bad = json.dumps(records[0]).replace('"statuses": {', '"statuses": {' + json.dumps(key) + ': "FAILED",')
            (directory / "core-0.json").write_text(bad)
            with self.assertRaisesRegex(GateError, "duplicate JSON key"):
                verify_receipts(directory)
            write(records)
            verify_receipts(directory)
            for mutation in ("missing", "foreign", "failed", "exit-code", "wrong-commit", "wrong-run", "different-inventory", "different-features", "different-ignored"):
                changed = copy.deepcopy(records)
                name = next(iter(changed[0]["statuses"]))
                if mutation == "missing":
                    del changed[0]["statuses"][name]
                elif mutation == "foreign":
                    changed[0]["statuses"]["unexpected"] = "ok"
                elif mutation == "failed":
                    changed[0]["statuses"][name] = "FAILED"
                elif mutation == "exit-code":
                    changed[0]["exit_code"] = 101
                elif mutation == "wrong-run":
                    changed[0]["run_id"] = "old-run"
                elif mutation == "wrong-commit":
                    changed[0]["commit"] = "old-source"
                elif mutation == "different-inventory":
                    changed[0]["inventory"].append("new::test")
                elif mutation == "different-features":
                    changed[0]["features"] = []
                else:
                    changed[0]["ignored"] = []
                write(changed)
                with self.subTest(mutation=mutation), self.assertRaises(GateError):
                    verify_receipts(directory)
            write(records)
            (directory / "lane-integration.json").unlink()
            with self.assertRaises(GateError):
                verify_receipts(directory)
            (directory / "lane-integration.json").write_text(json.dumps(dict(lane="integration", commit="source", run_id="old-run")))
            with self.assertRaises(GateError):
                verify_receipts(directory)
            (directory / "lane-integration.json").write_text(json.dumps(dict(lane="integration", commit="source", run_id="run")))
            (directory / "core-3.json").unlink()
            with self.assertRaises(OSError):
                verify_receipts(directory)


if __name__ == "__main__":
    unittest.main()
