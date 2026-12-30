"""Offline mutation tests against the actual reviewed Menrva inventories."""
import contextlib
import copy
import io
from pathlib import Path
import unittest
from unittest.mock import patch

import verify_menrva_plugin_receipt as verifier

ROOT = Path(__file__).resolve().parents[1]


class ProvenanceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        host = ROOT / verifier.HOST
        proof = ROOT / verifier.HOST_PROVENANCE
        cls.current = verifier.vendor_inventory(host)
        cls.originals = verifier.vendor_inventory(proof / "upstream", originals=True)
        cls.note = (host / "VENDORED").read_text().split()
        cls.host_receipt = (proof / "fork.tsv").read_bytes()
        cls.bundle_receipt = (ROOT / verifier.BUNDLE_PROVENANCE).read_bytes()
        with patch("sys.argv", ["verifier", "--repo", str(ROOT)]), contextlib.redirect_stdout(io.StringIO()):
            cls.rows, cls.blobs = verifier.main()

    def host(self, current, originals, receipt=None):
        return verifier.verify_host_fork(current, originals, self.note, self.host_receipt if receipt is None else receipt)

    def bundle(self, rows, blobs, receipt=None):
        return verifier.verify_bundled_fork(rows, blobs, self.bundle_receipt if receipt is None else receipt)

    def test_original_and_derived(self):
        self.host(self.current, self.originals)
        self.bundle(self.rows, self.blobs)

    def test_host_mutations(self):
        unchanged = next(p for p in self.current if p not in self.originals and p != "src/import_staging.rs")
        for path in ("src/lib.rs", unchanged, "src/import_staging.rs"):
            for op in ("change", "remove", "rename"):
                with self.subTest(path=path, op=op):
                    data = dict(self.current)
                    if op == "change":
                        data[path] += b"x"
                    elif op == "remove":
                        del data[path]
                    else:
                        data["renamed.rs"] = data.pop(path)
                    with self.assertRaises(AssertionError):
                        self.host(data, self.originals)
        with self.assertRaises(AssertionError):
            self.host(dict(self.current, **{"extra.rs": b"x"}), self.originals)

    def test_snapshot_mutations(self):
        path = "src/lib.rs"
        for op in ("change", "remove", "rename", "add"):
            with self.subTest(op=op):
                data = dict(self.originals)
                if op == "change":
                    data[path] += b"x"
                elif op == "remove":
                    del data[path]
                elif op == "rename":
                    data["renamed.rs"] = data.pop(path)
                else:
                    data["extra.rs"] = b"x"
                with self.assertRaises(AssertionError):
                    self.host(self.current, data)
        with self.assertRaises(AssertionError):
            self.host(self.current, self.originals, self.host_receipt + b"\n")

    def test_bundle_mutations(self):
        for name in ("storage-folder", "vector-layers", "brush-extras"):
            for field in (3, 5, 6, 7, 8):
                with self.subTest(name=name, field=field):
                    rows = copy.deepcopy(self.rows)
                    next(row for row in rows if row[0] == name)[field] += "x"
                    with self.assertRaises(AssertionError):
                        self.bundle(rows, self.blobs)
        with self.assertRaises(AssertionError):
            self.bundle(self.rows[:-1], self.blobs)
        with self.assertRaises(AssertionError):
            self.bundle(self.rows + [self.rows[0]], self.blobs)
        with self.assertRaises(AssertionError):
            self.bundle(self.rows, dict(self.blobs, **{"storage-folder": "0" * 40}))
        with self.assertRaises(AssertionError):
            self.bundle(self.rows, self.blobs, self.bundle_receipt + b"\n")


if __name__ == "__main__":
    unittest.main()
