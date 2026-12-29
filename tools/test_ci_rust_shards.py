#!/usr/bin/env python3
"""Small deterministic tests for the CI core coverage gate, independent of native GPU work."""
import copy
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from ci_rust_shards import GateError, SHARDS, shard_of, test_statuses, verify_receipts


class ShardGateTest(unittest.TestCase):
    def test_partition_includes_new_names_once(self):
        names = [f"module::case_{i}" for i in range(1000)] + ["new::future_test"]
        assigned = [{n for n in names if shard_of(n) == i} for i in range(SHARDS)]
        self.assertEqual(set.union(*assigned), set(names))
        self.assertEqual(sum(map(len, assigned)), len(names))
        self.assertTrue(all(assigned))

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

    def test_receipts_require_same_inventory_identity_and_exact_assignment(self):
        names = sorted(f"module::case_{i}" for i in range(40))
        ignored = names[::7]
        records = [dict(shard=i, commit="source", run_id="run", exit_code=0, features=["actual"], inventory=names, ignored=ignored,
                        statuses={n: "ignored" if n in ignored else "ok" for n in names if shard_of(n) == i})
                   for i in range(SHARDS)]
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {"GITHUB_SHA": "source", "GITHUB_RUN_ID": "run"}):
            directory = Path(temporary)

            def write(items):
                for i, item in enumerate(items):
                    (directory / f"core-{i}.json").write_text(json.dumps(item))

            write(records)
            for lane in ("other", "integration"):
                (directory / f"lane-{lane}.json").write_text(json.dumps(dict(lane=lane, commit="source", run_id="run")))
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
