#!/usr/bin/env python3
"""Manual observations only. Never attest shard coverage; pad cases have two explicit arms."""
import os
import re
import subprocess

import ci_rust_shards as shards
from ci_rust_shards import require


ANIMATION = "MENRVA_ANIMATION_PHASE_DIAGNOSTICS"
FLIGHT = "PROCRAFT_FLIGHT_TRACE"
PAD_REPLAY = "PROCRAFT_PAD_REPLAY_TRACE"
PAD_INK = "PROCRAFT_PAD_INK_TRACE"
PAD_CASES = {
    "pad-slider": ("brush_panel_tests::a_studio_slider_dragged_shows_on_the_drawing_pad_as_it_moves", PAD_REPLAY),
    "pad-first-ink": ("brush_panel_tests::a_studio_setting_changed_never_shows_the_pad_half_drawn_and_a_stroke_begun_then_is_laid_at_once", PAD_INK),
}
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


# Match the test-only Rust producers, including Debug for Duration, Option and Shares.
# Capture only unsigned integer fields so pad_match can enforce the runner's u64 limit.
PAD_N = r"(0|[1-9][0-9]{0,19})"
PAD_BOOL = r"(?:true|false)"
PAD_TIME = (r"(?:(?:0|[1-9][0-9]{0,2})ns|[1-9][0-9]{0,2}(?:\.[0-9]{0,2}[1-9])?µs|"
            r"[1-9][0-9]{0,2}(?:\.[0-9]{0,5}[1-9])?ms|([1-9][0-9]{0,19})(?:\.[0-9]{0,8}[1-9])?s)")
PAD_OPTION = rf"(?:None|Some\({PAD_TIME}\))"
# studio.rs sets spacing to 0.0083 + 2*sqrt(2)*unit**2.2. Debug f32 is
# fixed decimal here, with up to two leading fractional zeros and nine digits.
PAD_SPACING = r"(?:[12]\.(?:0|[0-9]{0,7}[1-9])|0\.(?:0|0{0,2}[1-9](?:[0-9]{0,7}[1-9])?))"
PAD_REPLAY_CAP = 128
PAD_INK_CAP = 512
PAD_ASK = re.compile(
    rf"PAD REPLAY ask={PAD_N} newest={PAD_N} result=(?:shown|given-up|changed|in-place) "
    rf"abandoned={PAD_BOOL} spacing={PAD_SPACING} queue={PAD_OPTION} setup={PAD_TIME} wall={PAD_TIME} "
    rf"published_after_drag={PAD_OPTION} Shares \{{ calls: {PAD_N}, wall: {PAD_TIME}, "
    rf"explicit_wait: {PAD_TIME}, longest: {PAD_TIME}, wait_in_longest: {PAD_TIME}, "
    rf"submissions: {PAD_N}, passes: {PAD_N}, stamp_work: {PAD_N}, composite_pixels: {PAD_N}, "
    rf"wet_pixels: {PAD_N}, windows: {PAD_N} \}}")
PAD_LOOK = re.compile(
    rf"  start={PAD_TIME} locked={PAD_TIME} frame={PAD_N} open={PAD_BOOL} queued={PAD_TIME} "
    rf"pixels={PAD_TIME} waited={PAD_TIME} done={PAD_TIME} ink=(?:None|Some\({PAD_N}\))")

# PadLive::told and PadSeen::told print measurements before the Rust assertions.
# A slow result is still evidence. Leave all timing and rendering decisions to libtest.
PAD_LIVE = (
    rf"a step shown after {PAD_N} ms, settled after {PAD_N} ms \({PAD_N} renders, {PAD_N} ms slept\); "
    rf"a drag: {PAD_N} updates, none for {PAD_N} ms at most, a step {PAD_N} ms old at most when shown, "
    rf"settled {PAD_N} ms after the last, the window's frames waiting {PAD_N}\.[0-9] ms at most "
    rf"and the app's reads {PAD_N} ms; a stroke inked after {PAD_N} ms at rest and {PAD_N} ms begun "
    rf"meanwhile \(the pad being drawn again: {PAD_BOOL}\), its calls {PAD_N} ms at most; "
    rf"{PAD_N} frames slept between shares in all")
PAD_SEEN = (
    rf"a stroke showed {PAD_N}% of its ink at least while the pad was drawn again \((?P<looks>{PAD_N}) looks, "
    rf"drawn again within {PAD_N} ms\); a stroke begun 50 ms after a change \(the pad still being drawn "
    rf"again: {PAD_BOOL}\) waited {PAD_N} ms at most, its first ink shown after {PAD_N} frames "
    rf"\({PAD_N} ms\), kept (?:None|Some\(\({PAD_N}, {PAD_N}\)\)), {PAD_N} pixels of it shown")
PAD_COMPARISON = {
    "pad-slider": (r"a share a frame \(as it was\): " + PAD_LIVE, " now: " + PAD_LIVE),
    "pad-first-ink": (
        rf"the pad drawn again in place took {PAD_N} frames at the first rate \(then paced at {PAD_N}\); "
        rf"a stroke on it at rest showed its first ink after {PAD_N} frames \({PAD_N} ms\)",
        " in place: " + PAD_SEEN, " on its second picture: " + PAD_SEEN,
        rf" {PAD_N} of 396000 pixels differ between the two at the end"),
}
# Search anywhere, then validate the entire line. A row appended to unrelated
# libtest chatter or a second report outside the capture must not disappear.
PAD_MARKER = re.compile(
    r"PAD\s+REPLAY|pad\s+ink|^\s*start\b|\b(?:a_frame|ask|newest|drag_base|published_after_drag|"
    r"band|primer|initial_frame|start|locked|queued|pixels|waited|ink)\s*=|"
    r"a share a frame|a step shown after|now:|the pad drawn again in place|in place:|"
    r"on its second picture:|a stroke showed|pixels differ between", re.I)


def pad_match(pattern, line):
    match = re.fullmatch(pattern, line)
    return (match and all(int(n) < 2**64 for n in match.groups() if n is not None)
            and int(match.groupdict().get("looks", 0)) < 2**32)


def check_pad_trace(choice, output, traced):
    require(not re.search(r"\bskipped:", output, re.I), "pad test skipped work")
    name = PAD_CASES[choice][0]
    marker = f"---- {name} stdout ----"
    rows = []
    captured = finished = False
    for line in output.split("\n"):
        if line == marker:
            require(not captured, "duplicate pad capture")
            captured = True
        elif PAD_MARKER.search(line):
            require(captured and not finished, "pad evidence outside the test capture")
            rows.append(line)
        elif captured and (line in ("successes:", "failures:") or line.startswith("test result:")):
            finished = True
    require(captured and finished, "missing complete pad capture")
    comparisons = PAD_COMPARISON[choice]
    require(len(rows) >= len(comparisons) and all(
        pad_match(pattern, line) for pattern, line in zip(comparisons, rows[-len(comparisons):])),
        "malformed or missing pad comparison")
    records = rows[:-len(comparisons)]
    if not traced:
        require(not records, "unexpected tracing in the uninstrumented arm")
        return
    if choice == "pad-slider":
        headers = [rf"PAD REPLAY a_frame={mode} step={PAD_N} drag_base={PAD_N} dropped=0"
                   for mode in ("true", "false")]
        row, capacity = PAD_ASK, PAD_REPLAY_CAP
    else:
        headers = [rf"pad ink 600x660 band={band} base={PAD_N} primer={PAD_TIME} initial_frame={PAD_N} "
                   rf"frames={PAD_N} elapsed={PAD_TIME} dropped=0" for band in (2, 3, 4)]
        row, capacity = PAD_LOOK, PAD_INK_CAP
    index = 0
    for section, header in enumerate(headers, 1):
        require(index < len(records) and pad_match(header, records[index]),
                f"missing, malformed or dropped {choice} section {section}")
        index += 1
        first = index
        while index < len(records) and pad_match(row, records[index]):
            index += 1
        require(1 <= index - first <= capacity, f"invalid {choice} row count in section {section}")
    require(index == len(records), f"extra or malformed {choice} records")


def pad_output(stream, choice, traced):
    # Allow 64 KiB for libtest, comparisons and incidental logging. Add room
    # for every producer header and row, even with full-width counts and times.
    remaining = 64 * 1024
    if traced:
        remaining += (2 * (1 + PAD_REPLAY_CAP) * 1024 if choice == "pad-slider"
                      else 3 * (1 + PAD_INK_CAP) * 512)
    chunks = []
    for chunk in iter(lambda: stream.readline(4096), ""):
        remaining -= len(chunk.encode("utf-8"))
        if remaining >= 0:
            print(chunk, end="", flush=True)
            chunks.append(chunk)
        # Continue draining even on overflow so the child can exit.
    return "".join(chunks), remaining < 0


def check_pad_success(name, output, filtered):
    # Rust 1.99 pretty --exact --show-output. The ordinary status, capture
    # banner and closing success list must all identify this same test.
    lines = output.split("\n")
    prefix = ["", "running 1 test", f"test {name} ... ok", "", "successes:", "", f"---- {name} stdout ----"]
    result = (rf"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; {filtered} filtered out; "
              r"finished in [0-9]+\.[0-9]{2}s")
    require(len(lines) > len(prefix) + 8 and lines[:len(prefix)] == prefix
            and lines[-8:-3] == ["", "", "successes:", f"    {name}", ""]
            and re.fullmatch(result, lines[-3]) and lines[-2:] == ["", ""],
            "expected the named pad libtest stdout block")
    # Permit app wait messages inside the capture, never a nested libtest block.
    require(not any("----" in line or "successes:" in line or "failures:" in line or "test result:" in line
                    or line.lstrip().startswith(("running ", "test ")) for line in lines[len(prefix):-8]),
            "unexpected nested pad test output")


def run_pad_pair(choice, name, flag, artifact, listing, env):
    # Two fresh processes in a fixed order on the same workspace-built executable.
    failures = []
    for traced in (False, True):
        label = "trace-on" if traced else "trace-off"
        child_env = dict(env)
        if traced:
            child_env[flag] = "1"
        print(f"Diagnostic only: {label} {name} {flag}={child_env.get(flag, 'unset')} "
              f"binary={artifact[2]} features={listing['features']}", flush=True)
        process = shards.unit_process(artifact, child_env,
                                      ["--test-threads=1", "--color", "never", "--format", "pretty",
                                       "--exact", name, "--show-output"])
        output, overflow = pad_output(process.stdout, choice, traced)
        code = process.wait()
        print(f"{label} process return code {code}", flush=True)
        if overflow:
            failures.append(f"{label}: output exceeded the pad evidence budget (exit {code})")
            print(failures[-1], flush=True)
            continue

        try:
            total = len(listing["inventory"])
            statuses = shards.test_statuses(output, [name], set(), total)
            shards.require_success(statuses, code)
            check_pad_success(name, output, total - 1)
        except shards.GateError as error:
            failures.append(f"{label}: {error}")
            print(failures[-1], flush=True)
        # Preserve assertion failures and inspect the captured report independently.
        try:
            check_pad_trace(choice, output, traced)
        except shards.GateError as error:
            failures.append(f"{label}: {error}")
            print(failures[-1], flush=True)
    require(not failures, "pad pair failed or incomplete: " + "; ".join(failures))


def main():
    choice = os.environ.pop("OBSERVATION", "")
    require(choice in CASES or choice in PAD_CASES, "select one listed observation")
    require(not {ANIMATION, FLIGHT, PAD_REPLAY, PAD_INK, "PROCRAFT_PAD_LIVE_AS_IT_WAS"}.intersection(os.environ),
            "inherited tracing or pad fault injection is not allowed")
    require(os.environ.get("WGPU_BACKEND") == "vulkan" and os.environ.get("PROCRAFT_REQUIRE_SOFTWARE_VULKAN") == "1"
            and os.environ.get("RUST_TEST_THREADS") == "1", "expected serial software Vulkan runner")
    name, flag = (PAD_CASES if choice in PAD_CASES else CASES)[choice]
    adapter()
    artifacts, env = shards.build_units()
    artifact, listing = shards.core_inventory(artifacts, env)
    names = listing["inventory"]
    require(names.count(name) == 1 and name not in listing["ignored"], "missing or ignored diagnostic case")
    if choice in PAD_CASES:
        return run_pad_pair(choice, name, flag, artifact, listing, env)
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
