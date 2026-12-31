"""One isolated, serial qualification: exact native shader differential and original core gates."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import time

SOURCE = "8727a81f8fb63e27dc4cad8f2dc7a2441bfb2234"
TREE = "8eee499d97ec2bcd1d48974dd805ab445c107d7d"
BASE = "3c2950dd464a3497a5c9c385e964133acc8be215"
BASE_TREE = "7c73059bdf88cd913acec80da4b38644b8024e8d"
LOCK = "0cd31fb03eb6cb5e04e6335fd807d20949853b68"
FILES = {
    "crates/gpu/src/canvas.rs": "747c38d8004cc133f7067c7e26426355cd5b5fb6",
    "crates/gpu/src/canvas/smudge.rs": "6b66da09b3e8e388a7e01e3011181406973a7265",
    "crates/gpu/src/shaders/smudge_compute.wgsl": "d13e4685a2576304982e0d23762153806ea3028d",
    "crates/gpu/src/shaders/smudge_resident.wgsl": "b8cc9fa8b27301c55f13657505297ebceb967c7d",
}
TESTS = {
    "crates/core/src/slow_gpu_hold_tests.rs": "c997d9ace7a5eff3775cda36bed7137b5bcaf736",
    "crates/core/src/brush_panel_tests.rs": "9a271ebb468484ef4a25a99229428db554204349",
}
SELECTORS = {
    "shader": "canvas::tests::shared_wet_rotation_matches_native_window_carry_and_pixels",
    "slow": "slow_gpu_hold_tests::on_a_slow_gpu_the_interface_and_touches_never_wait_on_its_backlog",
    "wet": "brush_panel_tests::a_studio_slider_dragged_shows_on_the_drawing_pad_as_it_moves",
}
MIB = 1024 * 1024

def need(value, why):
    if not value:
        raise RuntimeError(why)

def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def output(argv, cwd, env=None):
    return subprocess.check_output(argv, cwd=cwd, env=env, timeout=120).decode().strip()

def capture(argv, cwd, env, timeout, inherit_stderr=False):
    proc = subprocess.Popen(argv, cwd=cwd, env=env, start_new_session=True, stdout=subprocess.PIPE,
                            stderr=None if inherit_stderr else subprocess.PIPE)
    try:
        stdout, stderr = proc.communicate(timeout=timeout)
        return proc.returncode, stdout.decode(errors="replace"), (stderr or b"").decode(errors="replace")
    except subprocess.TimeoutExpired:
        for sig in (signal.SIGTERM, signal.SIGKILL):
            try:
                os.killpg(proc.pid, sig)
            except ProcessLookupError:
                break
            try:
                proc.wait(timeout=5)
                break
            except subprocess.TimeoutExpired:
                pass
        stdout, stderr = proc.communicate()
        return 124, stdout.decode(errors="replace"), (stderr or b"").decode(errors="replace")

def ensure_space(path, floor=6144):
    free = shutil.disk_usage(path).free // MIB
    print(f"Free disk: {free} MiB", flush=True)
    need(free >= floor, "runner resource floor reached")

def build(src, target, env, package, timeout):
    make = "menrva-" + package
    name = "menrva_" + package
    ensure_space(target)
    argv = ["cargo", "+1.99.0", "test", "--locked", "-p", make, "--lib", "--no-run", "--message-format=json"]
    print("Building", make, flush=True)
    rc, stdout, _ = capture(argv, src, env, timeout, inherit_stderr=True)
    events = []
    for line in stdout.splitlines():
        try:
            e = json.loads(line)
        except json.JSONDecodeError:
            print(line, flush=True)
            continue
        events.append(e)
        if e.get("reason") == "compiler-message":
            print(e["message"].get("rendered") or e["message"]["message"], flush=True)
    endings = [e for e in events if e.get("reason") == "build-finished"]
    need(rc == 0 and len(endings) == 1 and endings[0].get("success") is True, f"{make} compilation failed (exit {rc})")
    artifacts = [e for e in events if e.get("reason") == "compiler-artifact" and e.get("executable")
                 and e["profile"].get("test") is True and e["target"]["name"] == name
                 and Path(e["target"]["src_path"]).resolve() == src / "crates" / package / "src/lib.rs"
                 and Path(e["manifest_path"]).resolve() == src / "crates" / package / "Cargo.toml"]
    need(len(artifacts) == 1, f"{make} exact artifact missing or ambiguous")
    art = artifacts[0]
    path = Path(art["executable"])
    need(path.is_absolute() and path.is_file() and not path.is_symlink() and os.access(path, os.X_OK)
         and path.resolve().is_relative_to(target) and str(path) in art["filenames"], "invalid artifact")
    expected_hash = digest(path)
    print(f"{make} test executable SHA256: {expected_hash}", flush=True)
    links = []
    for event in events:
        if event.get("reason") == "build-script-executed":
            for linked in event.get("linked_paths", []):
                candidate = Path(linked.split("=", 1)[-1]).resolve()
                if candidate.is_dir() and candidate.is_relative_to(target):
                    links.append(str(candidate))
    libdir = output(["rustc", "+1.99.0", "--print", "target-libdir"], src, env)
    child_env = dict(env, LD_LIBRARY_PATH=os.pathsep.join(dict.fromkeys(
        links + [str(target / "debug/deps"), str(target / "debug"), libdir])))
    return path, expected_hash, child_env, src / "crates" / package

def exercise(label, build_result):
    binary, expected_hash, env, cwd = build_result
    ensure_space(cwd, 4608)
    need(digest(binary) == expected_hash, "executable identity changed")
    selector = SELECTORS[label]
    flags = ["--list", "--format", "pretty"]
    listed = output([str(binary), *flags], cwd, env)
    ignored = output([str(binary), "--ignored", *flags], cwd, env)
    need(listed.splitlines().count(selector + ": test") == 1 and selector + ": test" not in ignored.splitlines(),
         f"{label} is missing or ignored")
    run_env = dict(env)
    if label != "shader":
        # ONLY the wet shader is experimental; the GPU lock remains the original
        # synchronous path, and the original tests' code/limits stay identical.
        run_env["MENRVA_QUAL_SHARED_WET_ROTATION"] = "1"
    argv = [str(binary), "--exact", selector, "--test-threads=1", "--color", "never", "--format", "pretty", "--show-output"]
    print(f"Running exact {selector}", flush=True)
    rc, stdout, stderr = capture(argv, cwd, run_env, {"shader": 420, "slow": 300, "wet": 420}[label])
    print(stdout, end="" if stdout.endswith("\n") else "\n", flush=True)
    if stderr:
        print(stderr, end="" if stderr.endswith("\n") else "\n", file=sys.stderr, flush=True)
    text = stdout + "\n" + stderr
    passed = (rc == 0 and stdout.splitlines().count(f"test {selector} ... ok") == 1
              and len(re.findall(r"^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured;", stdout, re.M)) == 1
              and "skipped:" not in text.lower())
    marks = set(re.findall(r"MENRVA_QUAL_WET_PLOTS shared=true resident=(true|false) canvas=1000x1100", text))
    if label == "slow":
        passed = passed and "frames drawn at once (as before):" in text and "frames waiting for the GPU:" in text
    if label == "wet":
        passed = (passed and "a share a frame (as it was):" in text and " now: " in text
                  and bool(marks) and "MENRVA_QUAL_WET_PLOTS shared=false" not in text)
    partial = label == "shader" and "resident wet paint not admitted on this adapter; window differential only" in text
    print(f"{label}: exit={rc} qualified={passed} resident_unavailable={partial} active_routes={','.join(sorted(marks))}",
          flush=True)
    return passed, partial, marks

def main():
    src = Path(sys.argv[1]).resolve()
    need(output(["git", "rev-parse", "HEAD"], src) == SOURCE, "wrong candidate SHA")
    need(output(["git", "rev-parse", "HEAD^{tree}"], src) == TREE, "wrong candidate tree")
    need(output(["git", "rev-parse", "HEAD^"], src) == BASE, "wrong parent")
    need(output(["git", "rev-parse", "HEAD^^{tree}"], src) == BASE_TREE, "wrong baseline tree")
    need(set(output(["git", "diff", "--name-only", BASE, SOURCE], src).splitlines()) == set(FILES), "source delta")
    need(not output(["git", "status", "--porcelain", "--untracked-files=all"], src), "source is dirty")
    for name, oid in {**FILES, **TESTS, "Cargo.lock": LOCK}.items():
        need(output(["git", "hash-object", "--no-filters", name], src) == oid, f"source bytes: {name}")
    tmp = Path(os.environ["RUNNER_TEMP"]).resolve() / "menrva-focused-qualification"
    tmp.mkdir(exist_ok=False)
    for name in ("home", "cargo", "target", "tmp", "witness"):
        (tmp / name).mkdir()
    icd = Path(os.environ["VK_DRIVER_FILES"])
    need(icd.is_absolute() and icd.is_file() and os.environ["VK_ICD_FILENAMES"] == str(icd), "exclusive Vulkan ICD")
    manifest = json.loads(icd.read_text())
    need("libvulkan_lvp" in manifest["ICD"]["library_path"], "not lavapipe")
    rustup_home = Path(os.environ.get("RUSTUP_HOME", str(Path(os.environ["HOME"]) / ".rustup"))).resolve()
    env = {k: os.environ[k] for k in ("PATH", "LANG", "LC_ALL") if k in os.environ}
    env.update(HOME=str(tmp / "home"), CARGO_HOME=str(tmp / "cargo"), RUSTUP_HOME=str(rustup_home),
               CARGO_TARGET_DIR=str(tmp / "target"), CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="1",
               CARGO_TERM_COLOR="never", TMPDIR=str(tmp / "tmp"), WGPU_BACKEND="vulkan",
               VK_DRIVER_FILES=str(icd), VK_ICD_FILENAMES=str(icd), XDG_RUNTIME_DIR=os.environ["XDG_RUNTIME_DIR"],
               RUST_TEST_THREADS="1", PROCRAFT_REQUIRE_SOFTWARE_VULKAN="1",
               MENRVA_MIGRATION_WITNESS_DIR=str(tmp / "witness"))
    # The default rustup shims are already on the real PATH; --locked resolves
    # both packages under the exact checked Cargo.lock.
    target = tmp / "target"
    results = {}
    built = {}
    for package, timeout in (("core", 2100), ("gpu", 1000)):
        try:
            built[package] = build(src, target, env, package, timeout)
        except Exception as exc:
            print(f"{package}: build not qualified: {exc}", flush=True)
    for label, package in (("shader", "gpu"), ("slow", "core"), ("wet", "core")):
        if package not in built:
            results[label] = (False, False, set())
            print(f"{label}: not executed; exact build unavailable", flush=True)
            continue
        try:
            results[label] = exercise(label, built[package])
        except Exception as exc:
            results[label] = (False, False, set())
            print(f"{label}: qualification failed: {exc}", flush=True)
    if results["shader"][1] and "true" in results["wet"][2]:
        print("Resident route exercised by wet gate but not by correctness comparison.", flush=True)
        return 1
    return 0 if all(x[0] for x in results.values()) else 1

if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"Qualification refused: {exc}", file=sys.stderr, flush=True)
        sys.exit(2)
