"""Offline qualification for the independent GPUI experiment. Requires Python 3.11+."""
import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

PORT = Path(__file__).resolve().parent
ROOT = PORT.parents[1]
PACKAGE = "menrva-gpui-experiment"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
GPUI = ("gpui", "gpui_platform")
PLATFORM_FEATURES = {"font-kit", "wayland", "x11"}
FEATURE_EDGES = {
    "core-adapter": {"dep:menrva-core", "dep:image", "dep:png", "dep:rustix"},
    "native-viewport": {"core-adapter", "dep:menrva-engine", "dep:menrva-gpu", "dep:image"},
    "gpui-input": set(),
    "native-window-handle": {"dep:raw-window-handle"},
    "x11-tablet": {"native-window-handle", "dep:x11rb"},
    "wayland-tablet": {"dep:wayland-protocols"},
}
# Version, target, optional, defaults and requested features on the direct dependency.
PINS = {
    "image": ("0.25.10", None, True, False, set()),
    "unicode-segmentation": ("1.13.3", None, False, True, set()),
    "png": ("0.18.1", "cfg(unix)", True, True, set()),
    "rustix": ("1.1.5", "cfg(unix)", True, False, {"std", "fs"}),
    "raw-window-handle": ("0.6.2", None, True, True, set()),
    "x11rb": ("0.13.2", 'cfg(target_os = "linux")', True, True, {"xinput"}),
    "wayland-protocols": ("0.32.13", 'cfg(target_os = "linux")', True, True,
                          {"client", "staging", "unstable"}),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def run(args):
    print("+", *args, flush=True)
    return subprocess.check_output(args, cwd=PORT, text=True)


def get_lock():
    path = PORT / "Cargo.lock"
    raw = path.read_bytes()
    index = tomllib.loads(raw.decode())["package"]
    print("Nested lock SHA-256", hashlib.sha256(raw).hexdigest())
    for name in GPUI:
        rows = [p for p in index if p["name"] == name]
        require(len(rows) == 1 and rows[0]["version"] == "0.3.0"
                and rows[0].get("source") == REGISTRY, f"unexpected {name} lock identity")
    return index


def integration_sources():
    sources = {path.resolve() for path in (PORT / "tests").glob("*.rs")}
    sources.update(path.resolve() for path in (PORT / "tests").glob("*/main.rs"))
    return sources


def inspect_test_targets(targets):
    sources = integration_sources()
    enabled = {Path(t["src_path"]).resolve() for t in targets if t["kind"] == ["test"] and t["test"]}
    require(sources, "no integration test sources")
    missing = sorted(sources - enabled)
    require(not missing, f"missing or disabled integration tests: {missing}")
    print("Integration tests:", ", ".join(sorted(str(p.relative_to(PORT)) for p in enabled)))


def inspect_port(data, lock):
    require(Path(data["workspace_root"]).resolve() == PORT, "wrong workspace root")
    members = data["workspace_members"]
    require(len(members) == 1, "unexpected nested workspace members")
    packages = {p["id"]: p for p in data["packages"]}
    p = packages[members[0]]
    require(p["name"] == PACKAGE and p["publish"] == [], "expected a private GPUI shell")
    require(Path(p["manifest_path"]).resolve() == PORT / "Cargo.toml", "wrong manifest")
    require(p["rust_version"] == "1.100", "unexpected experiment Rust requirement")
    deps = {d["name"]: d for d in p["dependencies"]}
    for name in GPUI:
        d = deps[name]
        require(d["req"] == "=0.3.0" and d["source"] == REGISTRY and not d["optional"],
                f"unreviewed source or version of {name}")
    platform = deps["gpui_platform"]
    require(not platform["uses_default_features"]
            and PLATFORM_FEATURES <= set(platform["features"]), "incomplete platform features")
    for feature, edges in FEATURE_EDGES.items():
        require(set(p["features"][feature]) == edges, f"wrong dependency edges for {feature}")
    for crate in ("core", "engine", "gpu"):
        d = deps[f"menrva-{crate}"]
        require(d["optional"] and d["target"] is None
                and Path(d["path"]).resolve() == ROOT / "crates" / crate,
                f"wrong path or gate for menrva-{crate}")
    for name, (version, target, optional, defaults, features) in PINS.items():
        d = deps[name]
        require(d["req"] == "=" + version and d["source"] == REGISTRY
                and d["target"] == target and d["optional"] == optional
                and d["uses_default_features"] == defaults and set(d["features"]) == features,
                f"unexpected dependency declaration for {name}")
        require(any(r["name"] == name and r["version"] == version
                    and r.get("source") == REGISTRY for r in lock), f"missing locked {name}")
    require(any(t["kind"] == ["bin"] and t["name"] == PACKAGE and t["test"] for t in p["targets"])
            and any(t["kind"] == ["lib"] and t["test"] for t in p["targets"]),
            "missing application or library test target")
    inspect_test_targets(p["targets"])
    require(any(r["name"] == PACKAGE and r["version"] == p["version"] for r in lock),
            "package absent from nested lock")
    return packages


def enabled_features(requested):
    expected = set(requested)
    if "native-viewport" in expected:
        expected.add("core-adapter")
    if "x11-tablet" in expected:
        expected.add("native-window-handle")
    return expected


def inspect_graph(data, packages, requested, host, cfg):
    resolved = data["resolve"]
    require(resolved and resolved["root"] == data["workspace_members"][0], "missing root graph")
    nodes = {n["id"]: n for n in resolved["nodes"]}
    root = nodes[resolved["root"]]
    viewport = "native-viewport" in requested
    expected = enabled_features(requested)
    require(set(root["features"]) == expected, "unexpected feature activation")
    enabled = "core-adapter" in expected
    # GPUI and the core can pull in the same crates transitively even with a direct gate off.
    direct = {packages[d["pkg"]]["name"]: d["pkg"] for d in root["deps"]}
    require(set(GPUI) <= direct.keys(), "missing direct GPUI dependency")
    gates = {
        "menrva-core": enabled,
        "menrva-engine": viewport,
        "menrva-gpu": viewport,
        "image": enabled,
        "png": enabled and "unix" in cfg,
        "rustix": enabled and "unix" in cfg,
        "wayland-protocols": "wayland-tablet" in expected and 'target_os="linux"' in cfg,
        "raw-window-handle": "native-window-handle" in expected,
        "x11rb": "x11-tablet" in expected and 'target_os="linux"' in cfg,
        "unicode-segmentation": True,
    }
    for name, active in gates.items():
        require((name in direct) == active, f"unexpected direct dependency on {name}")
        if active and name in PINS:
            dep = packages[direct[name]]
            require(dep["source"] == REGISTRY and dep["version"] == PINS[name][0],
                    f"unexpected resolved identity for {name}")
    if enabled:
        require(direct["image"] in nodes[direct["gpui"]]["dependencies"],
                "GPUI and the experiment must share the same image package")
    visited = set()
    remaining = [root["id"]]
    while remaining:
        key = remaining.pop()
        if key in visited:
            continue
        visited.add(key)
        remaining.extend(nodes[key]["dependencies"])
    names = {packages[key]["name"] for key in visited}
    require("menrva-desktop" not in names, "shipping desktop entered the graph")
    for name in ("menrva-core", "menrva-engine", "menrva-gpu"):
        require((name in names) == enabled, f"unexpected reachability of {name}")
    for key in visited:
        p = packages[key]
        if p["name"] in GPUI:
            require(p["version"] == "0.3.0" and p["source"] == REGISTRY,
                    "unexpected resolved GPUI origin")
    require(set(GPUI) <= names, "GPUI dependencies missing")
    if "linux" in host:
        require({"gpui_platform_linux", "gpui_renderer_wgpu"} <= names, "Linux backend missing")
    elif "darwin" in host:
        require({"gpui_platform_macos", "gpui_platform_apple"} <= names, "Apple backend missing")
    elif "windows" in host:
        require({"gpui_platform_windows", "gpui_renderer_d3d11"} <= names, "Windows backend missing")
    wgpu = sorted(packages[key]["version"] for key in visited if packages[key]["name"] == "wgpu")
    print("Resolved host", host, "features", sorted(expected), "direct", sorted(direct),
          "reachable", len(visited), "wgpu", wgpu)


@dataclass(frozen=True)
class Suite:
    require_pass: bool
    deferred: str | None = None
    named_pass: str | None = None


REQUIRED = Suite(True)
GATED = Suite(False)
# All other integration targets, the library and the binary are always required.
CORE_ONLY = {
    "colour_pipeline_contract", "core_adapter_contract", "document_io_contract",
    "layer_history_contract", "material_parity_contract", "science_panel_custody_contract",
    "science_parity_contract",
}
# Each native target records its Unix restriction and the open-gate expectations.
NATIVE_FIXTURES = {
    "direct_selection_contract": (
        False, Suite(False, "closed_tool_deselect_has_one_undo_step_and_preserves_exact_layer_bytes")),
    "failed_bind_close_contract": (
        True, Suite(False, "failed_canvas_close_refuses_twice_and_retains_the_same_session")),
    "native_material_gallery_contract": (
        True, Suite(True, "native_aged_material_history_survives_gallery_reopen_but_not_compatible_copy",
                    "native_pixel_witness_pads_only_clear_right_and_bottom")),
    "paint_study_receipt_contract": (
        True, Suite(False, "cross_panel_same_stamp_and_turn_cannot_deliver_a_previous_client_receipt")),
}


def suite_plan(mode, unix):
    features = set() if mode == "default" else set(mode.split(","))
    require(features <= FEATURE_EDGES.keys(), f"unknown features in {mode}")
    native = "native-viewport" in features
    core = native or "core-adapter" in features
    targets = {p.relative_to(PORT).as_posix() for p in integration_sources()}
    require(targets, "no integration test sources")
    plan = dict.fromkeys(targets | {"src/lib.rs", "src/main.rs"}, REQUIRED)
    for name in CORE_ONLY:
        path = f"tests/{name}.rs"
        require(path in targets, f"missing adapter target {path}")
        if not core:
            plan[path] = GATED
    for name, (unix_only, fixture) in NATIVE_FIXTURES.items():
        path = f"tests/{name}.rs"
        require(path in targets, f"missing opt-in target {path}")
        plan[path] = fixture if native and (unix or not unix_only) else GATED
    return plan


def verify_report(text, plan):
    """Check the merged, uncolored Cargo and libtest output for one ordinary run."""
    pending = dict(plan)
    current = None
    total = None
    passed, ignored = set(), set()
    for line in text.splitlines():
        header = re.fullmatch(r"\s*Running (?:unittests )?((?:tests|src)/.+\.rs) \(.+\)", line.replace("\\", "/"))
        if header:
            require(current is None, f"missing summary for {current}")
            current = header[1]
            require(current in pending, f"unexpected or duplicate target {current}")
            total = None
            passed.clear()
            ignored.clear()
            continue
        start = re.fullmatch(r"running (\d+) tests?", line)
        if start:
            require(current is not None and total is None, "unexpected test count")
            total = int(start[1])
            continue
        case = re.fullmatch(r"test (\S+)(?: - should panic)? \.\.\. (ok|ignored)(?:, .*)?", line)
        if case:
            require(current is not None, "test outside a target")
            require(case[1] not in passed and case[1] not in ignored, f"duplicate test in {current}: {case[1]}")
            (passed if case[2] == "ok" else ignored).add(case[1])
        elif line.startswith("test result:"):
            require(current is not None, "unexpected test summary")
            counts = re.fullmatch(
                r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; 0 filtered out;.*", line)
            require(counts and total == len(passed) + len(ignored)
                    and (int(counts[1]), int(counts[2])) == (len(passed), len(ignored)),
                    f"{current}: failed, filtered or inconsistent summary: {line}")
            expected = pending.pop(current)
            if expected.require_pass:
                require(passed, f"{current}: no ordinary tests passed")
                if expected.named_pass:
                    require(expected.named_pass in passed, f"{current}: missing pass {expected.named_pass}")
            else:
                require(not passed, f"{current}: unexpected ordinary cases")
            if expected.deferred:
                require(ignored == {expected.deferred}, f"{current}: expected ignored fixture {expected.deferred}")
                status = f"opt-in pending: {expected.deferred}"
            elif expected == GATED:
                require(not ignored, f"{current}: unexpected ignored cases behind a closed gate")
                status = "gated"
            else:
                status = "required"
            print(current, f"passed={len(passed)} ignored={len(ignored)}", status)
            current = None
    require(not pending, f"missing target results: {sorted(pending)}")


def verify_link(mode, records, metadata):
    """Require the application binary itself, independently of libtest harnesses."""
    require(Path(metadata["workspace_root"]).resolve() == PORT, "unexpected link workspace")
    package, = metadata["packages"]
    require(package["name"] == PACKAGE and metadata["workspace_members"] == [package["id"]]
            and Path(package["manifest_path"]) == PORT / "Cargo.toml", "unexpected link package")
    target, = [t for t in package["targets"] if t["name"] == PACKAGE and t["kind"] == ["bin"]
               and Path(t["src_path"]) == PORT / "src/main.rs"]
    finished = [r for r in records if r["reason"] == "build-finished"]
    require(len(finished) == 1 and finished[0] is records[-1] and finished[0]["success"] is True,
            "missing or failed Cargo build completion")
    matches = [r for r in records if r["reason"] == "compiler-artifact" and r["target"] == target
               and r["package_id"] == package["id"] and r["manifest_path"] == package["manifest_path"]
               and r["profile"]["test"] is False]
    require(len(matches) == 1, f"expected one linked application, found {len(matches)}")
    artifact = matches[0]
    requested = [] if mode == "default" else mode.split(",")
    require(set(requested) <= FEATURE_EDGES.keys()
            and set(artifact["features"]) == enabled_features(requested), "wrong application features")
    path = artifact["executable"]
    require(path and path in artifact["filenames"], "no linked executable")
    binary = Path(path)
    require(binary.is_absolute() and binary.is_file() and os.access(binary, os.X_OK)
            and binary.resolve().is_relative_to(Path(metadata["target_directory"]).resolve()),
            "invalid linked executable")
    with binary.open("rb") as f:
        print("Linked", mode, binary, "SHA-256", hashlib.file_digest(f, "sha256").hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "graph", "link", "report"))
    parser.add_argument("report", nargs="*", metavar="ARG")
    args = parser.parse_args()
    if args.mode == "link":
        if len(args.report) != 2:
            parser.error("link requires MODE and a Cargo JSON stream")
        mode, log = args.report
        data = json.loads(run(["cargo", "metadata", "--frozen", "--no-deps", "--format-version", "1"]))
        records = [json.loads(line) for line in Path(log).read_text(encoding="utf-8").splitlines()]
        verify_link(mode, records, data)
        return
    if args.mode == "report":
        if len(args.report) != 2:
            parser.error("report requires MODE and a combined Cargo log")
        mode, log = args.report
        cfg = run(["rustc", "--print", "cfg"]).splitlines()
        verify_report(Path(log).read_text(encoding="utf-8"), suite_plan(mode, "unix" in cfg))
        return
    if args.report:
        parser.error("unexpected arguments")
    rust = run(["rustc", "-Vv"])
    print(rust.strip(), run(["cargo", "-V"]).strip(), sep="\n")
    host = next(line.removeprefix("host: ") for line in rust.splitlines() if line.startswith("host: "))
    pin = tomllib.loads((PORT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]
    require(pin["channel"] == "1.100.0" and {"clippy", "rustfmt"} <= set(pin["components"]),
            "unexpected GPUI toolchain or missing qualification components")
    release = next(line.split()[1] for line in rust.splitlines() if line.startswith("release: "))
    require(tuple(map(int, release.split(".")[:2])) >= (1, 100), "GPUI requires Rust 1.100+")
    manifest = str(PORT / "Cargo.toml")
    lock = get_lock()
    cfg = set(run(["rustc", "--print", "cfg", "--target", host]).splitlines())
    cases = [(), ("core-adapter",)]
    if args.mode == "graph":
        cases += [("native-viewport",), ("gpui-input",), ("wayland-tablet",),
                  ("native-window-handle",), ("x11-tablet",),
                  ("gpui-input", "wayland-tablet", "x11-tablet"),
                  ("native-viewport", "gpui-input", "wayland-tablet"),
                  ("native-viewport", "gpui-input", "wayland-tablet", "x11-tablet")]
    for requested in cases:
        command = ["cargo", "metadata", "--manifest-path", manifest, "--frozen", "--format-version", "1"]
        command += ["--filter-platform", host] if args.mode == "graph" else ["--no-deps"]
        if requested:
            command += ["--features", ",".join(requested)]
        data = json.loads(run(command))
        packages = inspect_port(data, lock)
        if args.mode == "graph":
            inspect_graph(data, packages, requested, host, cfg)
    if args.mode == "preflight":
        fmt = ["cargo", "fmt", "--manifest-path", manifest, "--package", PACKAGE, "--", "--check"]
        print("+", *fmt, flush=True)
        subprocess.run(fmt, cwd=PORT, check=True)
        print("Manifest and formatting passed. Dependency closure and native behavior are untested.")
    else:
        print("Offline host graphs resolved. Compile, link and native behavior are untested.")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, StopIteration, ValueError, subprocess.CalledProcessError) as exc:
        print(f"GPUI qualification failed: {exc}", file=sys.stderr)
        sys.exit(1)
