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
        return rows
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
    return rows


def pad_limit(choice, traced):
    # Allow 64 KiB for libtest, comparisons and incidental logging. Add room
    # for every producer header and row, even with full-width counts and times.
    remaining = 64 * 1024
    if traced:
        remaining += (2 * (1 + PAD_REPLAY_CAP) * 1024 if choice == "pad-slider"
                      else 3 * (1 + PAD_INK_CAP) * 512)
    return remaining


def pad_output(stream, choice, traced):
    remaining = pad_limit(choice, traced)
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
    if choice == "pad-slider":
        return run_private_pair(choice, name, flag, artifact, listing, env)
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


# This case uses the existing flight trace, but its per-thread share record
# is written directly to stderr. Keep stdout status and stderr separate.
SHARE_CASE = "autosave-studio-share"
SHARE_NAME = "autosave_hold_tests::an_autosave_with_strokes_left_to_lay_never_holds_up_the_brush_studio"
SHARE_U64 = r"(?:0|[1-9][0-9]{0,19})"
SHARE_U128 = r"(?:0|[1-9][0-9]{0,38})"
SHARE_REAL = r"(?:0|[1-9][0-9]{0,38})(?:\.[0-9]{1,40})?(?:e[+-]?[0-9]{1,3})?"
SHARE_BACKLOG = re.compile(
    rf"as the studio opened, work left to lay, held back, and laid: Some\(\(true, "
    rf"\(({SHARE_U64}), ({SHARE_U64})\), \(({SHARE_U64}), ({SHARE_U64})\)\)\); "
    rf"the GPU seen at Some\(({SHARE_REAL})\)"
)
SHARE_COMPARE = re.compile(
    rf"(as it was|now): the autosave held the canvas ({SHARE_REAL}) ms at most "
    rf"\(taken at [^\n;]+ on autosave {SHARE_U64} ms before; its longest share took ({SHARE_REAL}) ms, "
    rf"({SHARE_REAL}) waiting for the GPU: WorkHere \{{ submissions: ({SHARE_U64}), "
    rf"passes: ({SHARE_U64}), stamps: ({SHARE_U64}), canvases: ({SHARE_U64}), "
    rf"gpu_ms: ({SHARE_REAL}), waits: ({SHARE_U64}), waited_ms: ({SHARE_REAL}), "
    rf"waited_at: (?:None|Some\(Location \{{ [^\n]+ \}}\)) \}}\); "
    rf"the studio's longest call on the app's thread ({SHARE_REAL}) ms \((?:set_studio_setting|studio_settings)\); "
    rf"saved ({SHARE_U64}) ms after the last stroke"
)
SHARE_ROW = re.compile(
    rf"FLIGHT SHARE wall_ns=({SHARE_U128}) prepare_ns=({SHARE_U128}) ops_ns=({SHARE_U128}) "
    rf"finish_ns=({SHARE_U128}) guarded_native_us=({SHARE_U64}) submissions=({SHARE_U64}) "
    rf"passes=({SHARE_U64}) stamps=({SHARE_U64}) model_ms=({SHARE_REAL}) "
    rf"waits=({SHARE_U64}) waited_ms=({SHARE_REAL})"
)
SHARE_OWNER = r"([^\r\n]{1,256} ThreadId\([1-9][0-9]{0,19}\))"
SHARE_DETAIL = rf"calls={SHARE_U64} total_ms=({SHARE_REAL}) max_ms=({SHARE_REAL}) jobs_ge_5ms={SHARE_U64}"
SHARE_TRACE_OWNER = re.compile(
    rf"FLIGHT TRACE {SHARE_OWNER} guarded=(?:true|false) "
    rf"(?:NativeSubmit|ModelQueue|ClearSubmit|PublishBook|MarkerRegister|ThrottleWall|ThrottlePoll|"
    rf"SeenIdleWall|GeneralWait|GeneralPoll|CompletionRegister|PacedWall|PacedPoll): {SHARE_DETAIL} "
    rf"max_at=\S+:[1-9][0-9]*"
)
SHARE_CLEAR_OWNER = re.compile(
    rf"FLIGHT CLEAR SHAPE {SHARE_OWNER} guarded=(?:true|false) calls={SHARE_U64} buffers={SHARE_U64} "
    rf"parts={SHARE_U64} max_buffers={SHARE_U64} max_parts={SHARE_U64}"
)
SHARE_SITE_OWNER = re.compile(
    rf"FLIGHT SUBMIT SITE {SHARE_OWNER} guarded=(?:true|false) "
    rf"source=(?:other|\S+:[1-9][0-9]*:[1-9][0-9]*) {SHARE_DETAIL}"
)


SHARE_CAPTURE_MARKERS = ("as the studio opened", "every thread's longest hold",
                         "as it was: the autosave", "now: the autosave")
SHARE_FLIGHT_MARKER = re.compile(r"FLIGHT (?:SHARE|TRACE|CLEAR SHAPE|SUBMIT SITE|READ LOT)")
# The actual producer writes LF-delimited ASCII fields. Other controls and
# Unicode line separators cannot form a trusted marker row or adjacency.
SHARE_MARKER_CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029]")
# Readback-lot rows are a distinct producer; verify the marker shape
# if present but never use it to attribute share timing or report its fields.
SHARE_READ_LOT = re.compile(
    rf"FLIGHT READ LOT prior_ns={SHARE_U128} body_ns={SHARE_U128} "
    rf"candidates={SHARE_U64} reads={SHARE_U64}" +
    "".join(rf" {kind}={SHARE_U64}/{SHARE_U64}" for kind in (
        "ReadLayer", "ReadBuffer", "ReadAllocate", "ReadEncode", "ReadSubmit", "ReadScope", "ReadMap",
        "NativeSubmit", "ModelQueue", "PublishBook", "MarkerRegister", "ThrottleWall",
    ))
)
SHARE_LIMIT = 4 * 1024 * 1024
SHARE_HELD = re.compile(
    rf"autosave ({SHARE_REAL}) ms \(taken at [^\r\n;]+ on autosave {SHARE_U64} ms before\)"
)


def share_named_capture(output, filtered, code, name=SHARE_NAME):
    """Bind both successful and failed Rust 1.99 --show-output captures exactly."""
    lines = output.split("\n")
    marker = f"---- {name} stdout ----"
    require(lines.count(marker) == 1, "named capture absent or repeated")
    require(code in (0, 101), "not an ordinary completed libtest process")
    passed = code == 0
    status = "ok" if passed else "FAILED"
    begin = ["", "running 1 test", f"test {name} ... {status}", "", "successes:", ""]
    if not passed:
        begin += ["successes:", "", "failures:", ""]
    begin.append(marker)
    end = ["", "", "successes:" if passed else "failures:", f"    {name}", ""]
    counts = "1 passed; 0 failed" if passed else "0 passed; 1 failed"
    result = (rf"test result: {status}\. {counts}; 0 ignored; 0 measured; {filtered} filtered out; "
              r"finished in [0-9]+\.[0-9]{2}s")
    require(len(lines) > len(begin) + 8 and lines[:len(begin)] == begin and
            lines[-8:-3] == end and re.fullmatch(result, lines[-3]) and lines[-2:] == ["", ""],
            "malformed named libtest envelope")
    body = lines[len(begin):-8]
    require(not any("----" in line or "successes:" in line or "failures:" in line or
                    "test result:" in line or line.lstrip().startswith(("running ", "test ")) for line in body),
            "nested libtest capture")
    require(not any(any(token in line for token in SHARE_CAPTURE_MARKERS)
                    for line in lines[:len(begin)] + lines[-8:]), "comparison outside capture")
    require(not SHARE_FLIGHT_MARKER.search(output), "flight marker in stdout")
    return body, passed


def share_real(value):
    """A nonnegative finite real that survives conversion to the JSON number."""
    from decimal import Decimal, InvalidOperation
    from math import isfinite

    try:
        exact = Decimal(value)
        number = float(exact)
    except (InvalidOperation, OverflowError, ValueError):
        raise shards.GateError("invalid share real") from None
    require(exact.is_finite() and not exact.is_signed() and isfinite(number) and
            (exact.is_zero() or number > 0.0), "nonfinite, negative or underflowed share real")
    return number


def check_share_capture(body, stderr, traced, passed):
    import json
    from decimal import Decimal

    require(not any(re.search(r"\bskipped:", line, re.I) for line in body), "autosave fixture skipped work")
    backlog_rows, holder_rows, compare_rows = [], [], []
    for line in body:
        markers = [token for token in SHARE_CAPTURE_MARKERS if token in line]
        if not markers:
            continue
        require(len(markers) == 1, "ambiguous comparison marker")
        require(not SHARE_MARKER_CONTROL.search(line), "control character in comparison marker")
        token = markers[0]
        if token == SHARE_CAPTURE_MARKERS[0]:
            match = SHARE_BACKLOG.fullmatch(line)
            require(match is not None, "malformed autosave backlog")
            backlog_rows.append(match)
        elif token == SHARE_CAPTURE_MARKERS[1]:
            prefix = "every thread's longest hold: "
            require(line.startswith(prefix), "malformed autosave hold marker")
            try:
                holds = json.loads(line[len(prefix):])
            except (ValueError, RecursionError):
                raise shards.GateError("malformed autosave hold list") from None
            require(isinstance(holds, list) and all(isinstance(row, str) for row in holds),
                    "malformed autosave hold list")
            require(not any(SHARE_MARKER_CONTROL.search(row) for row in holds),
                    "control character in decoded hold marker")
            actual = [SHARE_HELD.fullmatch(row) for row in holds if row.startswith("autosave ")]
            require(len(actual) == 1 and actual[0] is not None, "missing unique autosave hold")
            holder_rows.append(actual[0])
        else:
            match = SHARE_COMPARE.fullmatch(line)
            require(match is not None, "malformed autosave comparison")
            compare_rows.append(match)
    order = [next(token for token in SHARE_CAPTURE_MARKERS if token in line)
             for line in body if any(token in line for token in SHARE_CAPTURE_MARKERS)]
    require(order == [SHARE_CAPTURE_MARKERS[0], SHARE_CAPTURE_MARKERS[1]] * 2 +
            list(SHARE_CAPTURE_MARKERS[2:]), "missing or out-of-order autosave comparison")
    require(len(backlog_rows) == len(holder_rows) == len(compare_rows) == 2, "missing autosave comparison records")
    counts_rows = []
    backlog_rates = []
    for match in backlog_rows:
        counts = list(map(int, match.groups()[:4]))
        rate = share_real(match[5])
        require(all(n.bit_length() <= 64 for n in counts) and sum(counts[:2]) > 0 and
                sum(counts[2:]) > 0 and rate > 0.0, "unproven autosave backlog")
        counts_rows.append(counts)
        backlog_rates.append(rate)
    comparison_reals = [{k: share_real(m[k]) for k in (2, 3, 4, 9, 11, 12)} for m in compare_rows]
    for held in holder_rows:
        share_real(held[1])
    was, now = compare_rows
    require(was[1] == "as it was" and now[1] == "now" and Decimal(was[2]) >= 2000 and
            Decimal(was[12]) >= 2000 and all(int(was[k]) == 0 for k in (5, 6, 7, 8, 10)) and
            all(Decimal(was[k]) == 0 for k in (3, 4, 9, 11)),
            "missing historic comparator witness")
    require(all(int(m[k]).bit_length() <= 64 for m in (was, now) for k in (5, 6, 7, 8, 10, 13)) and
            all(int(now[k]) > 0 for k in (5, 6, 7, 13)) and Decimal(now[3]) > 0,
            "missing current work/save witness")
    require(all(Decimal(m[2]) == Decimal(held[1]) for m, held in zip(compare_rows, holder_rows)),
            "comparison hold differs from sampled hold")
    # A successful original test cannot report clearly over-budget values.
    # The Rust assertions, not the rounded diagnostic values, own qualification.
    if passed:
        require(Decimal(now[2]) <= 100 and Decimal(now[12]) <= 60,
                "passed status contradicts reported timing")
    receipt = {}
    for label, rate, counts, m, reals in zip(("historic", "current"), backlog_rates, counts_rows,
                                             compare_rows, comparison_reals):
        receipt[label] = dict(held_back_in_place=counts[0], held_back_dry=counts[1], laid_in_place=counts[2],
                              laid_dry=counts[3], observed_dry_rate=rate, hold_ms=reals[2],
                              outer_share_ms=reals[3], explicit_wait_ms=reals[4], submissions=int(m[5]),
                              passes=int(m[6]), stamps=int(m[7]), canvases=int(m[8]), model_ms=reals[9],
                              waits=int(m[10]), modeled_wait_ms=reals[11], studio_call_ms=reals[12],
                              saved_after_ms=int(m[13]))
    trace_lines = stderr.split("\n")
    records = [(i, SHARE_ROW.fullmatch(line)) for i, line in enumerate(trace_lines) if "FLIGHT SHARE" in line]
    if not traced:
        require(not SHARE_FLIGHT_MARKER.search(stderr), "unexpected trace in baseline")
        return receipt
    require(records and all(m for _, m in records), "missing or malformed share trace")
    for _, match in records:
        share_real(match[9])
        share_real(match[11])
    for line in trace_lines:
        if not SHARE_FLIGHT_MARKER.search(line):
            continue
        require(not SHARE_MARKER_CONTROL.search(line), "control character in flight marker")
        # No marker buried within incidental text or an incomplete typed row.
        owner = (SHARE_TRACE_OWNER.fullmatch(line) or SHARE_CLEAR_OWNER.fullmatch(line) or
                 SHARE_SITE_OWNER.fullmatch(line))
        if owner:
            thread_id = int(owner[1].rsplit("ThreadId(", 1)[1][:-1])
            require(thread_id.bit_length() <= 64, "invalid producer thread identity")
            for value in owner.groups()[1:]:
                share_real(value)
        else:
            require(SHARE_ROW.fullmatch(line) or SHARE_READ_LOT.fullmatch(line), "malformed flight marker")
    owned = []
    for at, match in records:
        # One flight book writes its entire message with a locked stderr write.
        # Every share row needs a well-formed neighbor on both sides, with the
        # same producer thread identity, including rows from other threads.
        before = trace_lines[at-1] if at else ""
        after = trace_lines[at+1] if at+1 < len(trace_lines) else ""
        pre = SHARE_TRACE_OWNER.fullmatch(before) or SHARE_CLEAR_OWNER.fullmatch(before)
        post = SHARE_SITE_OWNER.fullmatch(after)
        require(pre and post and pre[1] == post[1], "ambiguous share flight owner")
        thread_id = int(pre[1].rsplit("ThreadId(", 1)[1][:-1])
        require(thread_id.bit_length() <= 64, "invalid producer thread identity")
        if pre[1].startswith("autosave ThreadId("):
            owned.append(match)
    require(len(owned) == 1, "expected one autosave-owned share trace")
    wall, prep, ops, finish, native, submissions, passes, stamps = map(int, owned[0].groups()[:8])
    require(all(n.bit_length() <= 128 for n in (wall, prep, ops, finish)) and
            all(n.bit_length() <= 64 for n in (native, submissions, passes, stamps, int(owned[0][10]))) and
            wall == prep + ops + finish and wall > 0 and native * 1000 <= wall and
            submissions > 0 and passes > 0 and stamps > 0, "invalid autosave phase partition")
    # Independent inner maximum; the guarded native time is nested inside
    # these phases. No locations, thread labels or arbitrary messages escape.
    receipt["inner_phase"] = dict(wall_ns=wall, prepare_ns=prep, ops_ns=ops, finish_ns=finish,
                                  guarded_native_us=native, submissions=submissions, passes=passes,
                                  stamps=stamps, model_ms=share_real(owned[0][9]), waits=int(owned[0][10]),
                                  waited_ms=share_real(owned[0][11]))
    return receipt


def read_share_stream(stream, limit=SHARE_LIMIT):
    # Read bytes, not text, concurrently to EOF even after an overflow. No
    # malformed text can stop a reader and block the other pipe. Discard the
    # entire accumulated prefix if the cap is exceeded.
    retained = bytearray()
    overflow = False
    try:
        for chunk in iter(lambda: stream.read(65536), b""):
            if not overflow:
                if len(retained) + len(chunk) <= limit:
                    retained.extend(chunk)
                else:
                    retained.clear()
                    overflow = True
    except OSError:
        return None, "read-error"
    finally:
        stream.close()
    return (None, "overflow") if overflow else (retained, None)


def share_binary_identity(binary):
    import hashlib
    import stat

    def identity(st):
        require(stat.S_ISREG(st.st_mode), "diagnostic binary is not a regular file")
        return st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns

    # Match the actual file and path before and after hashing, without
    # exposing any path or filesystem metadata. Reject symlink replacement.
    descriptor = os.open(binary, os.O_RDONLY | os.O_CLOEXEC | os.O_NOFOLLOW)
    with os.fdopen(descriptor, "rb") as file:
        before = identity(os.fstat(file.fileno()))
        require(before == identity(os.lstat(binary)), "diagnostic binary changed before hashing")
        digest = hashlib.sha256()
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(chunk)
        require(before == identity(os.fstat(file.fileno())) == identity(os.lstat(binary)),
                "diagnostic binary changed during hashing")
    return before, digest.hexdigest()


def run_share_pair(artifact, listing, env):
    return run_private_pair(SHARE_CASE, SHARE_NAME, FLIGHT, artifact, listing, env)


def run_private_pair(choice, name, flag, artifact, listing, env):
    import json
    from concurrent.futures import ThreadPoolExecutor
    from pathlib import Path

    require(flag not in env, "inherited diagnostic tracing is not allowed")
    failures = []
    package, _, binary = artifact
    directory = Path(package["manifest_path"]).parent
    args = ["--test-threads=1", "--color", "never", "--format", "pretty", "--exact", name, "--show-output"]
    try:
        original = share_binary_identity(binary)
    except (OSError, shards.GateError):
        raise shards.GateError("unable to identify diagnostic executable") from None
    print(f"Diagnostic binary before sha256={original[1]}", flush=True)
    for traced in (False, True):
        label = "trace-on" if traced else "trace-off"
        child_env = dict(env, CARGO_MANIFEST_DIR=str(directory))
        if traced:
            child_env[flag] = "1"
        print(f"Diagnostic only: {label} {name}", flush=True)
        limit = SHARE_LIMIT if choice == SHARE_CASE else pad_limit(choice, traced)
        try:
            process = subprocess.Popen([str(binary), *args], cwd=directory, env=child_env,
                                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        except OSError:
            failures.append(f"{label}: could not start diagnostic process")
            break
        with ThreadPoolExecutor(max_workers=2) as readers:
            out = readers.submit(read_share_stream, process.stdout, limit)
            err = readers.submit(read_share_stream, process.stderr, limit)
            stdout_bytes, out_error = out.result()
            stderr_bytes, err_error = err.result()
        code = process.wait()
        print(f"{label} process return code {code}", flush=True)
        try:
            checked = share_binary_identity(binary)
        except (OSError, shards.GateError):
            failures.append(f"{label}: executable identity unavailable after process")
            break
        print(f"Diagnostic binary {'after' if traced else 'between'} sha256={checked[1]}", flush=True)
        if checked != original:
            failures.append(f"{label}: executable changed during pair")
            break
        if out_error or err_error:
            failures.append(f"{label}: bounded byte capture incomplete")
            continue
        try:
            # Only after both readers reached EOF and child exited.
            stdout = stdout_bytes.decode("utf-8", errors="strict")
            stderr = stderr_bytes.decode("utf-8", errors="strict")
        except UnicodeDecodeError:
            failures.append(f"{label}: invalid UTF-8 evidence")
            continue
        try:
            total = len(listing["inventory"])
            body, passed = share_named_capture(stdout, total - 1, code, name)
            if choice == SHARE_CASE:
                receipt = check_share_capture(body, stderr, traced, passed)
                evidence = "numeric evidence: " + json.dumps(receipt, sort_keys=True, allow_nan=False)
            else:
                statuses = shards.test_statuses(stdout, [name], set(), total)
                if passed:
                    shards.require_success(statuses, code)
                    check_pad_success(name, stdout, total - 1)
                # Rust captures eprintln! with the test. Never use direct stderr as replay evidence.
                require(not any(PAD_MARKER.search(line) for line in stderr.split("\n"))
                        and not re.search(r"\bskipped:", stderr, re.I), "unexpected pad evidence on stderr")
                # Only full-matched producer rows can leave the capture, even on exit 101.
                evidence = "pad evidence:\n" + "\n".join(check_pad_trace(choice, stdout, traced))
        except shards.GateError:
            # Never relay raw parser context, child text, or an overflow prefix.
            failures.append(f"{label}: malformed or incomplete named evidence")
            continue
        print(f"{label} {evidence}", flush=True)
        if not passed:
            failures.append(f"{label}: test failure (exit {code})")
    kind = "autosave share" if choice == SHARE_CASE else "pad"
    require(not failures, f"{kind} pair failed or incomplete: " + "; ".join(failures))


def main():
    choice = os.environ.pop("OBSERVATION", "")
    require(choice in CASES or choice in PAD_CASES or choice == SHARE_CASE, "select one listed observation")
    require(not {ANIMATION, FLIGHT, PAD_REPLAY, PAD_INK, "PROCRAFT_PAD_LIVE_AS_IT_WAS"}.intersection(os.environ),
            "inherited tracing or pad fault injection is not allowed")
    require(os.environ.get("WGPU_BACKEND") == "vulkan" and os.environ.get("PROCRAFT_REQUIRE_SOFTWARE_VULKAN") == "1"
            and os.environ.get("RUST_TEST_THREADS") == "1", "expected serial software Vulkan runner")
    name, flag = ((SHARE_NAME, FLIGHT) if choice == SHARE_CASE
                  else (PAD_CASES if choice in PAD_CASES else CASES)[choice])
    adapter()
    artifacts, env = shards.build_units()
    artifact, listing = shards.core_inventory(artifacts, env)
    names = listing["inventory"]
    require(names.count(name) == 1 and name not in listing["ignored"], "missing or ignored diagnostic case")
    if choice == SHARE_CASE:
        return run_share_pair(artifact, listing, env)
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
