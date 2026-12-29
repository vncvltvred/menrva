#!/usr/bin/env python3
"""Run seven PR 9 regressions before CI's ordinary, unfiltered workspace tests."""

import json
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
STUDIO = "brushes::tests::native_studio_combined_preview_cancelled_at_both_real_turns_never_claims_renderer"
MIGRATION = "plugin_migrate_tests::each_plugin_the_app_comes_with_answers_as_it_did_before_version_2"
PEN = "touch_gpu_tests::a_fast_pens_events_and_lift_wait_for_the_frames_and_the_picture_is_the_same"
DUAL = "tests::a_wet_dual_brushs_stroke_gone_back_to_a_mark_ends_as_with_its_second_put_together_apart"
STOCK = "tests::stock_wet_brushes_laid_in_runs_come_out_as_laid_stamp_by_stamp"
FILL = "wet_material::alpha_lock_noop_tests::actual_zero_selection_fill_preserves_wet_store_and_redo"
MODEL = "scene3d::tests::native_rejected_picture_transform_keeps_existing_projection_and_exact_source_modes"
CASES = [STUDIO, MIGRATION, PEN, DUAL, STOCK, FILL, MODEL]
ADAPTER = "report_headless_adapter"
BRUSHES = ["the default brush", "Highpoint", "Lestrade", "Elfin Saddle", "Goodwill"]


def require(condition, message):
    if not condition:
        raise SystemExit(f"Core repair diagnostics failed: {message}")


def build():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT
    ))
    # Keep the same package selection and feature unification as the full run.
    result = subprocess.run(
        ["cargo", "test", "--workspace", "--exclude", "menrva-web-view", "--locked",
         "--no-run", "--message-format=json"],
        cwd=ROOT, stdout=subprocess.PIPE, text=True,
    )
    events = [json.loads(line) for line in result.stdout.splitlines()]
    for event in events:
        if event["reason"] == "compiler-message":
            print(event["message"]["rendered"] or event["message"]["message"], flush=True)
    result.check_returncode()
    finished = [e for e in events if e["reason"] == "build-finished"]
    require(len(finished) == 1 and finished[0] is events[-1] and finished[0]["success"] is True,
            "expected a complete, successful Cargo build stream")
    return metadata, [e for e in events if e["reason"] == "compiler-artifact"]


def executable(metadata, artifacts, crate, name, kind, source):
    directory = ROOT / "crates" / crate
    manifest = str(directory / "Cargo.toml")
    package, = [p for p in metadata["packages"]
                if p["name"] == f"menrva-{crate}" and p["manifest_path"] == manifest
                and p["id"] in metadata["workspace_members"]]
    target, = [t for t in package["targets"] if t["name"] == name and kind in t["kind"]
               and t["src_path"] == str(directory / source)]
    matches = [a for a in artifacts if a["package_id"] == package["id"] and a["target"] == target
               and a["manifest_path"] == manifest and a["profile"]["test"] is True]
    require(len(matches) == 1, f"expected one {name} test artifact, got {len(matches)}")
    artifact = matches[0]
    path = artifact["executable"]
    require(path and path in artifact["filenames"], f"missing {name} test executable")
    binary = Path(path)
    require(binary.is_absolute() and binary.is_file() and os.access(binary, os.X_OK)
            and binary.resolve().is_relative_to(Path(metadata["target_directory"]).resolve()),
            f"invalid executable for {name}: {path}")
    return binary, directory


def run(target, names, *, ignored=False):
    binary, directory = target
    print(f"Running {names} in {binary}", flush=True)
    result = subprocess.run(
        [binary, "--exact", *names, "--test-threads=1", "--color", "never", "--show-output",
         *(["--ignored"] if ignored else [])],
        cwd=directory, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )
    print(result.stdout, flush=True)
    result.check_returncode()
    # libtest exits zero even when exact filters match nothing or only ignored cases.
    count = len(names)
    require(re.findall(r"^running (\d+) tests?$", result.stdout, re.M) == [str(count)],
            f"expected exactly {count} tests")
    statuses = re.findall(r"^test (\S+) \.\.\. (.*)$", result.stdout, re.M)
    require(len(set(names)) == count and sorted(statuses) == sorted((n, "ok") for n in names),
            f"wrong cases or statuses: {statuses}")
    summaries = re.findall(r"^test result: (.*)$", result.stdout, re.M)
    require(len(summaries) == 1 and summaries[0].startswith(
        f"ok. {count} passed; 0 failed; 0 ignored; 0 measured; "), "incomplete test summary")
    require(not re.search(r"\bskip(?:ped)?\b|\bleft out\b", result.stdout, re.I), "a fixture skipped work")
    sections = re.findall(r"^---- (\S+) stdout ----\n(.*?)(?=^---- \S+ stdout ----$|^successes:$)",
                          result.stdout, re.M | re.S)
    # libtest omits empty output sections. Stock explicitly prints a skip if either GPU
    # is missing. Selection Fill requires its GPU via expect. Both are quiet on success
    # and must still have their own exact passing status above.
    reported = {n for n, _ in sections}
    require(len(reported) == len(sections) and reported <= set(names)
            and set(names) - reported <= {STOCK, FILL}, "missing or duplicate execution evidence")
    return dict(sections)


def main():
    require(os.environ.get("WGPU_BACKEND") == "vulkan"
            and os.environ.get("PROCRAFT_REQUIRE_SOFTWARE_VULKAN") == "1"
            and os.environ.get("RUST_TEST_THREADS") == "1", "expected the serial software Vulkan job")
    metadata, artifacts = build()
    core = executable(metadata, artifacts, "core", "menrva_core", "lib", "src/lib.rs")
    adapter = executable(metadata, artifacts, "gpu", "gpu_choice", "test", "tests/gpu_choice.rs")
    evidence = run(adapter, [ADAPTER], ignored=True)
    require(len(re.findall(r"^Headless adapter: .+ \(Vulkan, Cpu\),", evidence[ADAPTER], re.M)) == 1,
            "software Vulkan adapter was not observed")

    witness = Path(os.environ["MENRVA_MIGRATION_WITNESS_DIR"]) / "bundled-default/goldens.txt"
    require(not witness.exists(), "migration witness must be from this invocation")
    output = run(core, CASES)
    # A missing brush, device or canvas can return early without a panic. Require
    # both render paths, leaving the existing mark and pixel assertions in Rust.
    joined = re.findall(
        r"^wet dual \(joined (true|false)\): marks \d+/\d+/\d+, rewinds \d+/\d+, "
        r"live rewind bytes at lift \d+$", output[DUAL], re.M)
    require(joined == ["true", "false"], f"incomplete wet dual comparison: {joined}")
    admission = (
        "NATIVE PROJECTED PICTURE ADMISSION EXECUTED: retained carried RGBA, rejected atomic edits, "
        "exact straight/premultiplied projection, reset and history"
    )
    require(output[MODEL].splitlines().count(admission) == 1, "missing or duplicate model admission proof")
    marker = "NATIVE STUDIO COMBINED RETIRED AT BOTH SERIALIZED TURNS EXECUTED"
    require(output[STUDIO].splitlines().count(marker) == 1, "missing or duplicate Studio GPU completion")
    expected = (core[1] / "src/plugin_migrate_current_cpu.txt").read_text().strip()
    require(witness.is_file() and expected and expected == witness.read_text().strip()
            and expected in output[MIGRATION],
            "missing or inconsistent migration output")
    # A missing device or brush can make fast_stroke return None and skip an iteration.
    brushes = re.findall(
        r"^ *(.+?): 0 of 4194304 bytes differ from the stroke taken as it came \(by 0 at most\); "
        r"0 of 17 frames showed other than it had by then$", output[PEN], re.M)
    require(brushes == BRUSHES, f"incomplete pen comparisons: {brushes}")
    print("Focused checks passed. The full workspace run is still required.")


if __name__ == "__main__":
    main()
