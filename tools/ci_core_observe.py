#!/usr/bin/env python3
"""Manual observations only. Never attest shard coverage or rerun an assertion."""
import os
import re
import subprocess

import ci_rust_shards as shards
from ci_rust_shards import require


ANIMATION = "MENRVA_ANIMATION_PHASE_DIAGNOSTICS"
FLIGHT = "PROCRAFT_FLIGHT_TRACE"
CASES = {
    "animation": ("tests::playing_an_animation_draws_each_frame_within_its_time", ANIMATION),
    "slow-hold": ("slow_gpu_hold_tests::on_a_slow_gpu_the_interface_and_touches_never_wait_on_its_backlog", FLIGHT),
    "light-overlap": ("slow_gpu_hold_tests::a_light_brush_s_frames_overlap_a_gpu_that_keeps_up", FLIGHT),
}


def check_exit(label, code):
    print(f"{label} process return code {code}", flush=True)
    if code:
        raise SystemExit(code if code > 0 else 128 - code)


def adapter():
    result = subprocess.run(
        ["cargo", "test", "-p", "menrva-gpu", "--test", "gpu_choice", "report_headless_adapter",
         "--", "--ignored", "--exact", "--nocapture"],
        cwd=shards.ROOT, stdout=subprocess.PIPE, text=True,
    )
    print(result.stdout, flush=True)
    check_exit("Adapter", result.returncode)
    reports = re.findall(r"^test report_headless_adapter \.\.\. Headless adapter: .+ \(Vulkan, Cpu\),", result.stdout, re.M)
    summaries = re.findall(r"^test result: (.*)$", result.stdout, re.M)
    require(len(reports) == 1 and len(summaries) == 1 and
            summaries[0].startswith("ok. 1 passed; 0 failed; 0 ignored; 0 measured; "),
            "missing software Vulkan adapter evidence")


def check_animation_trace(output):
    # Match the Rust Debug representation in trace_animation_playback. The
    # payload is structural evidence only. The Rust test owns the deadline.
    def shape(pattern):
        # Each unsigned Rust type below contributes exactly one capture.
        unsigned = r"u(8|32|64|128)\b"
        widths = [int(bits) for bits in re.findall(unsigned, pattern)]
        regex = re.compile(re.sub(unsigned, r"(0|[1-9][0-9]{0,38})", pattern))
        require(regex.groups == len(widths), "invalid animation field schema")

        def matches(line):
            match = regex.fullmatch(line)
            return match and all(value is None or int(value).bit_length() <= bits
                                 for value, bits in zip(match.groups(), widths))

        return matches

    flag = r"(?:true|false)"
    real = r"(?:NaN|-?(?:inf|(?:0|[1-9][0-9]*)(?:\.[0-9]+(?:e-?[0-9]+)?|e-?[0-9]+)))"
    rate = rf"(?:None|Some\({real}\))"
    copies = rf"(?:None|Some\(\(u8, {flag}\)\))"
    shown = r"ShownCost \{ kept: u64, direct: u64, made: u64, taps: u32 \}"
    render = (r"RenderNote \{ in_place: u64, dry: u64, sent: u64, "
              rf"in_place_rate: {rate}, dry_rate: {rate}, left: {flag}, tips: u64 \}}")
    resident = ", ".join([flag] * 12)
    snapshot = (r"\(\[u64, u64, u64, u64, u64, u64\], "
                rf"\(u64, u64, u64, \[{resident}\]\), "
                rf"\((?:None|Some\(u64\)), {flag}, {flag}, {flag}\), "
                rf"\({copies}, {shown}, {render}, u64\)\)")
    payload = shape(r"\[u128, u128, u128, u128, u128\], \(u64, u64, u64, u64, u128\), " + snapshot + r"\)")

    # The copy option also contains double parentheses, but its second
    # field is Boolean. Count numeric row starts even inside other lines.
    lines = output.split("\n")
    header = ("rows: (phase 0 setup, 1 still, 2 warm playback, 3-4 measured; slot; frame index); "
              "ns set/draw/register/callback tail/total; polls/submissions/render passes/stamps/wrapped GPU wait ns; "
              "post-frame snapshot")
    require(lines.count(header) == 1, "expected one animation row header")
    start = lines.index(header) + 1
    require(start >= 2 and shape("initial snapshot: " + snapshot)(lines[start - 2]),
            "missing or malformed initial animation snapshot")
    require(len(re.findall(r"\(\(\s*[0-9]+\s*,\s*[0-9]+", output)) == 49
            and sum(line.lstrip().startswith("((") for line in lines) == 49
            and len(lines) >= start + 51, "expected exactly 49 animation rows")

    # Twelve unheld frames, played once per round in this fixture.
    at = start
    for phase, count in enumerate((3, 10, 12, 12, 12)):
        for slot in range(count):
            frame = "None" if phase < 2 else f"Some({slot})"
            prefix = f"(({phase}, {slot}, {frame}), "
            require(lines[at].startswith(prefix) and payload(lines[at][len(prefix):]),
                    f"malformed animation record at phase {phase} slot {slot}")
            at += 1

    # Timestamp cohorts may be absent or include earlier work.
    times = ", ".join([real] * 10)
    cohort = (r"(?:None|Some\(PassTimesSaid \{ ms: \[" + times + r"\], timed: u64, untimed: u64, "
              r"frames: u64, rule_pixels: u64, rule_listed: u64, composited: u64 \}\))")
    require(shape(r"available GPU timestamp cohorts \(may contain earlier work or omit pending receipts\): "
                  rf"initial {cohort}; setup {cohort}; still {cohort}; playback \[{cohort}, {cohort}, {cohort}\]")(lines[at]),
            "missing or malformed animation timestamp cohorts")
    ms = r"(?:0|[1-9][0-9]*)\.[0-9]{2} ms"
    require(output.count("opt-in animation phases:") == 1 and
            re.fullmatch(rf"opt-in animation phases: median {ms}, longest {ms}, still {ms}; budget [0-9]+\.[0-9] ms",
                         lines[at + 1]), "expected one complete animation deadline report")

    require(start >= 4, "missing animation headings")
    columns = ("snapshot columns: frames/composites/composited pixels/layers composited/layers left out/copied pixels; "
               "budget/history/most/resident by ID; play/busy/packing/wants frame; copies/shown work/render/errors")
    require(lines[start - 3] == columns, "missing or malformed animation snapshot columns")

    # Pinned wgpu-types 30.0.1 Debug fields on this software Vulkan path.
    quoted = r'"(?:[^"\\\x00-\x1f\x7f]|\\(?:["\\nrt0]|u\{[0-9a-f]{1,6}\}))*"'
    heading = (r"animation phase observations \(separate opt-in run; not presentation\): "
               rf"AdapterInfo \{{ name: {quoted}, vendor: u32, device: u32, device_type: Cpu, "
               rf"device_pci_bus_id: {quoted}, driver: {quoted}, driver_info: {quoted}, backend: Vulkan, "
               r"subgroup_min_size: u32, subgroup_max_size: u32, "
               rf"transient_saves_memory: (?:None|Some\({flag}\)), limit_bucket: None \}}")
    adapter, delimiter, ids = lines[start - 4].rpartition("; frame IDs ")
    require(delimiter and shape(heading)(adapter)
            and shape(r"\[" + ", ".join(["u64"] * 12) + r"\]")(ids)
            and len(set(ids[1:-1].split(", "))) == 12, "missing or malformed animation adapter or frame IDs")

    # Rust 1.99 pretty --exact --show-output, including both successes
    # sections. Bind the complete producer block to this one test. Keep
    # counting row starts over all stdout above, including outside it.
    name = CASES["animation"][0]
    prefix = ["", "running 1 test", f"test {name} ... ok", "", "successes:", "", f"---- {name} stdout ----"]
    suffix = lines[at + 2:]
    result = (r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
              r"(?:0|[1-9][0-9]*) filtered out; finished in [0-9]+\.[0-9]{2}s")
    require(lines[:start - 4] == prefix and len(suffix) == 8
            and suffix[:5] == ["", "", "successes:", f"    {name}", ""]
            and re.fullmatch(result, suffix[5]) and suffix[6:] == ["", ""],
            "expected the named animation libtest stdout block")


def check_trace(choice, output):
    require(not re.search(r"\bskipped:", output, re.I), "test skipped work")
    if choice == "animation":
        return check_animation_trace(output)
    rows = re.findall(r"^HOLD (PACE|TRACE) (?:activity|frames)=(\d+).*", output, re.M)
    require([kind for kind, _ in rows] == ["PACE", "TRACE"] * 2 and all(int(n) for _, n in rows)
            and len(re.findall(r"^HOLD PACE activity=\d+ window=[1-9]\d* missing=0 dropped=0 ", output, re.M)) == 2
            and len(re.findall(r"^HOLD TRACE frames=\d+ dropped=0 ", output, re.M)) == 2,
            "incomplete before/after hold observations")
    # ModelQueue is only emitted when the modeled submission actually blocks.
    if choice == "slow-hold":
        require(0 <= output.find("frames drawn at once (as before):") < output.find("frames waiting for the GPU:"),
                "missing before/after backlog result")
    else:
        require(output.count("a light brush's frames: ") == 1, "missing frame overlap result")


def main():
    choice = os.environ.pop("OBSERVATION", "")
    require(choice in CASES, "select one listed observation")
    require(not {ANIMATION, FLIGHT}.intersection(os.environ), "inherited tracing is not allowed")
    require(os.environ.get("WGPU_BACKEND") == "vulkan" and os.environ.get("PROCRAFT_REQUIRE_SOFTWARE_VULKAN") == "1"
            and os.environ.get("RUST_TEST_THREADS") == "1", "expected serial software Vulkan runner")
    name, flag = CASES[choice]
    adapter()
    artifacts, env = shards.build_units()
    artifact, listing = shards.core_inventory(artifacts, env)
    names = listing["inventory"]
    require(names.count(name) == 1 and name not in listing["ignored"], "missing or ignored diagnostic case")
    print(f"Diagnostic only: {name} {flag}=1 binary={artifact[2]} features={listing['features']}", flush=True)
    # Preserve the ordinary libtest status line. Show captured output on both success and failure.
    # Flight trace writes directly to inherited stderr, outside the stdout status parser.
    process = shards.unit_process(artifact, dict(env, **{flag: "1"}),
                                  ["--test-threads=1", "--color", "never", "--format", "pretty",
                                   "--exact", name, "--show-output"])
    lines = []
    for line in process.stdout:
        print(line, end="", flush=True)
        lines.append(line)
    code = process.wait()
    check_exit("Instrumented test", code)
    output = "".join(lines)
    require(f"test {name} ... ok" in output.splitlines(), "missing exact ordinary test status")
    shards.require_success(shards.test_statuses(output, [name], set(), len(names)), code)
    check_trace(choice, output)


if __name__ == "__main__":
    try:
        main()
    except shards.GateError as error:
        raise SystemExit(f"Diagnostic evidence incomplete: {error}") from error
