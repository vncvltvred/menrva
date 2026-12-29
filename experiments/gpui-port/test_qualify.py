"""Regression checks for the GPUI serial test report. No device or Cargo required."""
from contextlib import redirect_stdout
from io import StringIO
from unittest import TestCase, main

import qualify


def suite(path, *results):
    title = "unittests " + path if path.startswith("src/") else path
    passed = sum(result.endswith(" ... ok") for result in results)
    ignored = len(results) - passed
    lines = [f"     Running {title} (target/debug/test)", f"running {len(results)} tests"]
    lines.extend("test " + result for result in results)
    lines.append(f"test result: ok. {passed} passed; 0 failed; {ignored} ignored; 0 measured; 0 filtered out;")
    return "\n".join(lines) + "\n"


class ReportTests(TestCase):
    def check(self, plan, text):
        with redirect_stdout(StringIO()):
            qualify.verify_report(text, plan)

    def test_feature_and_host_gates(self):
        for mode, unix, closed, pending in [
            ("default", True, 11, 0),
            ("gpui-input,x11-tablet,wayland-tablet", True, 11, 0),
            ("core-adapter", True, 4, 0),
            ("native-viewport", True, 0, 4),
            ("native-viewport,gpui-input", False, 3, 1),
        ]:
            with self.subTest(mode=mode, unix=unix):
                plan = qualify.suite_plan(mode, unix)
                self.assertEqual(sum(v == qualify.GATED for v in plan.values()), closed)
                self.assertEqual(sum(v.deferred is not None for v in plan.values()), pending)
                log = ""
                for path, rule in plan.items():
                    cases = []
                    if rule.require_pass:
                        cases.append((rule.named_pass or "case") + " ... ok")
                    if rule.deferred:
                        cases.append(f"{rule.deferred} ... ignored, needs device")
                    log += suite(path, *cases)
                self.check(plan, log)

    def test_skipped_required_suite_and_count_preserving_substitutions(self):
        active, gated = "tests/active.rs", "tests/adapter.rs"
        plan = {active: qualify.REQUIRED, gated: qualify.GATED}
        ordinary, empty = suite(active, "case ... ok"), suite(gated)
        self.check(plan, ordinary + empty)
        for bad in [empty, ordinary, ordinary + ordinary, suite(active) + suite(gated, "wrong ... ok"),
                    suite(active, "case ... ignored") + empty, ordinary.replace("0 filtered", "1 filtered") + empty,
                    ordinary.replace("0 failed", "1 failed") + empty, ordinary + empty.split("test result:")[0]]:
            with self.subTest(log=bad), self.assertRaises(ValueError):
                self.check(plan, bad)

    def test_ignored_only_requires_the_exact_case_and_an_open_gate(self):
        plan = qualify.suite_plan("native-viewport", unix=True)
        for stem in ["direct_selection_contract", "failed_bind_close_contract", "paint_study_receipt_contract"]:
            target = f"tests/{stem}.rs"
            name = plan[target].deferred
            pending = suite(target, f"{name} ... ignored, requires GPU")
            self.check({target: plan[target]}, pending)
            for bad in ["", suite(target), suite(target, "other ... ignored"), suite(target, f"{name} ... ok")]:
                with self.subTest(target=target, log=bad), self.assertRaises(ValueError):
                    self.check({target: plan[target]}, bad)
            with self.assertRaises(ValueError):
                self.check({target: qualify.GATED}, pending)

    def test_gallery_requires_both_the_pixel_check_and_pending_device_case(self):
        path = "tests/native_material_gallery_contract.rs"
        plan = {path: qualify.suite_plan("native-viewport", unix=True)[path]}
        pixel = "native_pixel_witness_pads_only_clear_right_and_bottom ... ok"
        device = "native_aged_material_history_survives_gallery_reopen_but_not_compatible_copy ... ignored"
        self.check(plan, suite(path, pixel, device))
        for cases in [(device,), (pixel,), ("other ... ok", device), (pixel, "other ... ignored")]:
            with self.subTest(cases=cases), self.assertRaises(ValueError):
                self.check(plan, suite(path, *cases))


if __name__ == "__main__":
    main()
