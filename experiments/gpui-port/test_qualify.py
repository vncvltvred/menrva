"""Regression checks for the GPUI serial test report. No device or Cargo required."""
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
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
                        names = rule.required_passes or (rule.named_pass or "case",)
                        cases.extend(name + " ... ok" for name in names)
                    cases.extend(name + " ... ignored" for name in rule.required_ignored)
                    if rule.deferred:
                        cases.append(f"{rule.deferred} ... ignored, needs device")
                    log += suite(path, *cases)
                self.check(plan, log)

    def test_moved_library_witnesses_are_individually_required(self):
        rule = qualify.suite_plan("default", unix=True)["src/lib.rs"]
        plan = {"src/lib.rs": rule}
        cases = [name + " ... ok" for name in rule.required_passes]
        self.check(plan, suite("src/lib.rs", *cases))
        for index in range(len(cases)):
            changed = cases[:]
            changed[index] = "unrelated ... ok"
            with self.subTest(missing=cases[index]), self.assertRaises(ValueError):
                self.check(plan, suite("src/lib.rs", *changed))

    def test_layer_workers_and_pending_devices_follow_distinct_gates(self):
        workers = qualify.LAYER_WORKER_CASES
        devices = qualify.LAYER_DEVICE_CASES
        self.assertEqual((len(set(workers)), len(set(devices))), (5, 5))
        target = "src/lib.rs"
        for mode, core, native in [
            ("default", False, False), ("core-adapter", True, False),
            ("native-viewport,gpui-input,wayland-tablet,x11-tablet", True, True),
        ]:
            rule = qualify.suite_plan(mode, unix=True, linux=True)[target]
            plan = {target: rule}
            rows = [name + " ... ok" for name in rule.required_passes if name not in workers]
            rows.extend(n + " ... ignored" for n in rule.required_ignored if n not in devices)
            rows.append("another_module::device ... ignored, needs device")
            if core:
                rows.extend(name + " ... ok" for name in workers)
            if native:
                rows.extend(name + " ... ignored, needs device" for name in devices)
            self.check(plan, suite(target, *rows))
            for name in workers + devices:
                rest = [row for row in rows if not row.startswith(name + " ")]
                expected = ("ok" if core else None) if name in workers else ("ignored" if native else None)
                for result in ("ok", "ignored", None):
                    if result != expected:
                        changed = rest + ([name + " ... " + result] if result else [])
                        with self.subTest(mode=mode, case=name, result=result), self.assertRaises(ValueError):
                            self.check(plan, suite(target, *changed))

    def test_document_receipts_follow_adapter_viewport_and_unix_gates(self):
        target = "src/lib.rs"
        prefixes = ("document_session::", "document_worker::")
        for mode, unix, ordinary, pending in [
            ("default", True, 0, 0), ("core-adapter", False, 34, 0), ("core-adapter", True, 35, 0),
            ("native-viewport", False, 35, 5), ("native-viewport", True, 36, 6),
        ]:
            rule = qualify.suite_plan(mode, unix)[target]
            plan = {target: rule}
            passed, ignored, closed = (
                {n for n in names if n.startswith(prefixes)}
                for names in (rule.required_passes, rule.required_ignored, rule.closed_cases)
            )
            self.assertEqual((len(passed), len(ignored), len(passed | ignored | closed)), (ordinary, pending, 42))
            rows = [n + " ... ok" for n in rule.required_passes]
            rows.extend(n + " ... ignored" for n in rule.required_ignored)
            self.check(plan, suite(target, *rows))
            for name in passed | ignored:
                changed = [row.replace(name + " ...", "unrelated ...") for row in rows]
                with self.subTest(mode=mode, unix=unix, missing=name), self.assertRaises(ValueError):
                    self.check(plan, suite(target, *changed))
            for name in closed:
                with self.subTest(mode=mode, unix=unix, leaked=name), self.assertRaises(ValueError):
                    self.check(plan, suite(target, *rows, name + " ... ok"))

    def test_viewport_and_gallery_receipts_follow_their_own_gates(self):
        target = "src/lib.rs"
        runtime = (
            "viewport_runtime::tests::only_the_latest_deadline_or_a_single_progress_retry_can_fire",
            "viewport_runtime::tests::retirement_waits_for_the_exact_reply_and_does_not_republish_without_credit",
            "viewport_runtime::tests::coalesced_wake_retains_front_and_rejects_late_or_failed_replacements",
        )
        worker = "viewport_runtime::worker_tests::owner_to_native_viewport"
        preview = "gallery_view::tests::completed_preview_cannot_follow_a_reordered_or_restored_browse_row"
        focus = ("native_focus::connected_focus_contract::"
                 "gallery_header_chooser_cancel_and_back_restore_before_a_fresh_editor_owner")
        for mode, core, native in [
            ("default", False, False), ("gpui-input,x11-tablet,wayland-tablet", False, False),
            ("core-adapter", True, False), ("native-viewport", True, True),
            ("native-viewport,gpui-input,wayland-tablet,x11-tablet", True, True),
        ]:
            for unix, linux in [(False, False), (True, False), (True, True)]:
                rule = qualify.suite_plan(mode, unix, linux)[target]
                plan = {target: rule}
                expected = dict.fromkeys(runtime, "ok" if native else None)
                expected[worker] = "ignored" if native else None
                expected[preview] = "ok" if core and unix else None
                expected[focus] = "ok" if unix else None
                rows = [n + " ... ok" for n in rule.required_passes if n not in expected]
                rows.extend(n + " ... ignored" for n in rule.required_ignored if n not in expected)
                rows.extend(f"{n} ... {status}" for n, status in expected.items() if status)
                rows.extend(["other ... ok", "device ... ignored"])
                self.check(plan, suite(target, *rows))
                for name, status in expected.items():
                    # Keep both counts fixed, including when leaking a case through a closed gate.
                    for result, spare in (("ok", "other"), ("ignored", "device")):
                        changed = [row.replace(name + " ...", "unrelated ...") for row in rows]
                        if result != status:
                            changed[changed.index(f"{spare} ... {result}")] = f"{name} ... {result}"
                        with self.subTest(mode=mode, unix=unix, linux=linux, name=name, result=result):
                            with self.assertRaisesRegex(ValueError, name):
                                self.check(plan, suite(target, *changed))

    def test_gallery_search_and_layout_receipts_match_source_targets(self):
        lib = "src/lib.rs"
        workspace = "tests/workspace_integration_contract.rs"
        search = ("native_focus::focus_editor_integration::"
                  "search_key_down_repeats_tab_escape_and_modal_restore_never_retarget_an_editor_press")
        reset = "reset_collapsed_studio_sizes_preserves_other_presets_and_reconciles_focus"
        recent = "gallery_view::tests::recent_sort_keeps_saved_ties_selection_and_preview_identity"
        paging = "gallery_view::tests::paging_releases_ready_rows_and_reads_each_thumbnail_again"
        for mode, core in [
            ("default", False), ("gpui-input,wayland-tablet,x11-tablet", False),
            ("core-adapter", True), ("native-viewport", True),
            ("native-viewport,gpui-input,wayland-tablet,x11-tablet", True),
        ]:
            for unix, linux in [(False, False), (True, False), (True, True)]:
                plan = qualify.suite_plan(mode, unix, linux)
                for target, name, enabled in [
                    (lib, search, True), (workspace, reset, True),
                    (lib, recent, core and unix), (lib, paging, core and unix),
                ]:
                    rule = plan[target]
                    rows = [n + " ... ok" for n in rule.required_passes if n != name]
                    rows.extend(n + " ... ignored" for n in rule.required_ignored)
                    # Swap a name without changing the pass or ignore count.
                    for status in (None, "ok", "ignored"):
                        passed = name if status == "ok" else "other"
                        ignored = name if status == "ignored" else "device"
                        log = suite(target, *rows, passed + " ... ok", ignored + " ... ignored")
                        with self.subTest(mode=mode, unix=unix, linux=linux, name=name, status=status):
                            if status == ("ok" if enabled else None):
                                self.check({target: rule}, log)
                            else:
                                with self.assertRaisesRegex(ValueError, name):
                                    self.check({target: rule}, log)

    def test_science_receipts_follow_adapter_and_viewport(self):
        lib = "src/lib.rs"
        custody = "tests/science_panel_custody_contract.rs"
        parity = "tests/science_parity_contract.rs"
        spectral = "prepared_spectral_source_blocks_legacy_modes_but_does_not_supply_a_captured_cell"
        viewport = {
            "science_studio::session_tests::reference_widgets_are_shared_buttons_without_worker_requests",
            "science_studio::session_tests::context_choices_need_a_local_staged_chip_and_never_request_samples",
        }
        for mode, core, native in [
            ("default", False, False), ("gpui-input,x11-tablet", False, False),
            ("core-adapter", True, False), ("native-viewport", True, True),
            ("native-viewport,gpui-input,wayland-tablet,x11-tablet", True, True),
        ]:
            for unix, linux in [(False, False), (True, True)]:
                plan = qualify.suite_plan(mode, unix, linux)
                for path, count in [(lib, 18 if native else 16), (custody, 5), (parity, 9)]:
                    rule = plan[path]
                    if path != lib and not core:
                        self.assertEqual(rule, qualify.GATED)
                        continue
                    passes = {n for n in rule.required_passes if path != lib or n.startswith("science_studio::")}
                    self.assertEqual(len(passes), count if core else 0)
                    if path == lib:
                        closed = {n for n in rule.closed_cases if n.startswith("science_studio::")}
                        self.assertEqual(len(passes | closed), 18)
                        self.assertEqual(passes & viewport, viewport if native else set())
                        self.assertEqual(closed & viewport, set() if native else viewport)
                    else:
                        self.assertEqual(rule.required_ignored, (spectral,) if path == custody else ())
                    rows = [n + " ... ok" for n in rule.required_passes]
                    rows.extend(n + " ... ignored" for n in rule.required_ignored)
                    self.check({path: rule}, suite(path, *rows))
                    if path == lib:
                        for name in closed:
                            with self.subTest(mode=mode, leaked=name), self.assertRaisesRegex(ValueError, name):
                                self.check({path: rule}, suite(path, *rows, name + " ... ok"))
                    for name in passes | ({spectral} if path == custody else set()):
                        changed = [r.replace(name + " ...", "unrelated ...") for r in rows]
                        with self.subTest(mode=mode, path=path, name=name), self.assertRaisesRegex(ValueError, name):
                            self.check({path: rule}, suite(path, *changed))

    def test_sibling_history_requires_an_ordinary_native_viewport_pass(self):
        name = "layers_panel::actual_sibling_move_has_one_native_history_step"
        target = "src/lib.rs"
        for mode, native in [
            ("default", False), ("core-adapter", False), ("native-viewport", True),
            ("native-viewport,gpui-input,wayland-tablet,x11-tablet", True),
        ]:
            rule = qualify.suite_plan(mode, unix=True, linux=True)[target]
            plan = {target: rule}
            rows = [n + " ... ok" for n in rule.required_passes if n != name]
            rows.extend(n + " ... ignored" for n in rule.required_ignored)
            passed = [name + " ... ok"]
            wrong_path = ["layers_panel::tests::actual_sibling_move_has_one_native_history_step ... ok"]
            self.check(plan, suite(target, *(rows + passed if native else rows)))
            invalid = [[], wrong_path] if native else [passed]
            for extra in [*invalid, [name + " ... ignored"]]:
                with self.subTest(mode=mode, extra=extra), self.assertRaises(ValueError):
                    self.check(plan, suite(target, *rows, *extra))

    def test_xi2_receipts_follow_model_host_and_core_gates(self):
        target = "src/lib.rs"
        backend = "native_input::backend_contract::"
        host = backend + "x11::host::"
        model = (
            backend + "tests::device_identity_is_unique_within_each_discovery_reply",
            backend + "tests::physical_source_and_tool_identity_are_both_required",
            backend + "tests::held_pen_lands_at_the_first_real_pressure_and_lifts_once",
            backend + "tests::only_a_continuous_primary_press_on_the_same_canvas_can_wait",
            backend + "tests::seat_rejects_competing_tip_and_held_motion_after_rearm",
            "native_input::platform_pen::tests::xi2_validates_lone_tilt_even_on_a_pressureless_lift",
        )
        window = (
            host + "tests::late_close_and_resize_cannot_retire_a_refocused_canvas_on_the_same_document",
            host + "tests::exact_device_set_and_paired_tilt_are_rechecked",
            host + "tests::swapping_stylus_and_eraser_ids_requires_new_approval",
            host + "tests::overlapping_tablet_cannot_supply_the_active_erasers_lift",
            host + "tests::real_dispatcher_retries_only_busy_and_keeps_equal_time_order",
            host + "tests::disconnect_dropped_packet_or_blur_cancel_once_even_under_pressure",
            host + "tests::close_and_resize_defer_to_the_original_worker_barrier",
        )
        connected = window + (
            host + "tests::only_a_returned_matching_busy_contact_can_be_retried",
            host + "tests::offered_contacts_and_pending_cancellation_hold_the_draw_slot",
            host + "timing::clock_checks::wrapped_xi2_lift_on_draw_and_hold_deadline_precedes_tick",
        )
        names = model + connected
        for mode, linux_cases in [
            ("default", ()), ("native-window-handle", ()), ("gpui-input", ()), ("x11-tablet", ()),
            ("native-viewport,gpui-input", ()), ("native-viewport,x11-tablet", ()),
            ("gpui-input,x11-tablet", window), ("gpui-input,wayland-tablet,x11-tablet", window),
            ("core-adapter,gpui-input,x11-tablet", connected),
            ("native-viewport,gpui-input,wayland-tablet,x11-tablet", connected),
        ]:
            for unix, linux in [(False, False), (True, False), (True, True)]:
                rule = qualify.suite_plan(mode, unix, linux)[target]
                plan = {target: rule}
                active = model + (linux_cases if linux else ())
                rows = [n + " ... ok" for n in rule.required_passes if n not in names]
                rows.extend(n + " ... ignored" for n in rule.required_ignored if n not in names)
                for name in names:
                    others = [n + " ... ok" for n in active if n != name]
                    # Replace one pass and one ignored row without changing either count.
                    for status in (None, "ok", "ignored"):
                        passed = name if status == "ok" else "other"
                        ignored = name if status == "ignored" else "device"
                        log = suite(target, *rows, *others, passed + " ... ok", ignored + " ... ignored")
                        with self.subTest(mode=mode, unix=unix, linux=linux, name=name, status=status):
                            if status == ("ok" if name in active else None):
                                self.check(plan, log)
                            else:
                                with self.assertRaisesRegex(ValueError, name):
                                    self.check(plan, log)

    def test_expected_panic_cannot_replace_a_named_ordinary_pass(self):
        mode = "native-viewport,gpui-input,wayland-tablet,x11-tablet"
        for path, rule in qualify.suite_plan(mode, unix=True, linux=True).items():
            names = rule.required_passes + ((rule.named_pass,) if rule.named_pass else ())
            if not names:
                continue
            rows = [n + " ... ok" for n in names]
            rows.extend(n + " ... ignored" for n in rule.required_ignored)
            if rule.deferred:
                rows.append(rule.deferred + " ... ignored")
            rows.append("unrelated - should panic ... ok")
            self.check({path: rule}, suite(path, *rows))
            for i, name in enumerate(names):
                changed = rows[:]
                changed[i] = name + " - should panic ... ok"
                with self.subTest(path=path, name=name), self.assertRaisesRegex(ValueError, name):
                    self.check({path: rule}, suite(path, *changed))

    def test_editable_pen_history_is_pending_only_with_native_viewport(self):
        target = "tests/pen_history_contract.rs"
        pen = "editable_gpu::editable_pen_pressure_tilt_eraser_and_one_undo_per_press"
        ordinary = "source_shaped_reports_preserve_axes_and_do_not_reuse_a_press_ticket ... ok"
        for mode, native in [
            ("default", False), ("core-adapter", False), ("gpui-input,x11-tablet", False),
            ("native-viewport", True), ("native-viewport,gpui-input,wayland-tablet,x11-tablet", True),
        ]:
            for unix, linux in [(False, False), (True, False), (True, True)]:
                plan = {target: qualify.suite_plan(mode, unix, linux)[target]}
                pending = suite(target, ordinary, pen + " ... ignored, requires GPU")
                replacement = suite(target, ordinary, "unrelated ... ignored")
                self.check(plan, pending if native else replacement)
                invalid = [replacement, suite(target, ordinary)] if native else [pending]
                for bad in [*invalid, suite(target, ordinary, pen + " ... ok")]:
                    with self.subTest(mode=mode, unix=unix, linux=linux), self.assertRaisesRegex(ValueError, pen):
                        self.check(plan, bad)

    def test_binary_native_worker_gate_matches_linux(self):
        for linux in (False, True):
            rule = qualify.suite_plan("native-viewport", unix=True, linux=linux)["src/main.rs"]
            plan = {"src/main.rs": rule}
            cases = [name + " ... ok" for name in rule.required_passes]
            self.assertEqual(len(cases), 2 if linux else 1)
            self.check(plan, suite("src/main.rs", *cases))
            if linux:
                with self.assertRaises(ValueError):
                    self.check(plan, suite("src/main.rs", cases[0]))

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


class LinkTests(TestCase):
    def test_require_one_application_for_the_current_workspace_and_features(self):
        with TemporaryDirectory() as tmp:
            binary = Path(tmp) / qualify.PACKAGE
            binary.write_bytes(b"fixture only")
            binary.chmod(0o700)
            target = dict(kind=["bin"], name=qualify.PACKAGE, src_path=str(qualify.PORT / "src/main.rs"))
            package = dict(id="local", name=qualify.PACKAGE, targets=[target],
                           manifest_path=str(qualify.PORT / "Cargo.toml"))
            data = dict(workspace_root=str(qualify.PORT), packages=[package],
                        workspace_members=["local"], target_directory=tmp)
            app = dict(reason="compiler-artifact", target=target, package_id="local", features=[],
                       manifest_path=package["manifest_path"], profile={"test": False},
                       executable=str(binary), filenames=[str(binary)])
            harness = dict(app, profile={"test": True})
            end = dict(reason="build-finished", success=True)
            with redirect_stdout(StringIO()):
                qualify.verify_link("default", [harness, app, end], data)
            for case in ([harness, end], [app, app, end], [app], [end, app], [app, dict(end, success=False)],
                         [dict(app, package_id="wrong"), end], [dict(app, features=["gpui-input"]), end],
                         [dict(app, executable=None), end], [dict(app, filenames=[]), end]):
                with self.subTest(case=case), self.assertRaises(ValueError):
                    qualify.verify_link("default", case, data)


if __name__ == "__main__":
    main()
