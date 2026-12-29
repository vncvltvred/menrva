"""Offline qualification for the independent GPUI experiment. Requires Python 3.11+."""
import argparse
import hashlib
import json
from pathlib import Path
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


def inspect_test_targets(targets):
    sources = {path.resolve() for path in (PORT / "tests").glob("*.rs")}
    sources.update(path.resolve() for path in (PORT / "tests").glob("*/main.rs"))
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


def inspect_graph(data, packages, requested, host, cfg):
    resolved = data["resolve"]
    require(resolved and resolved["root"] == data["workspace_members"][0], "missing root graph")
    nodes = {n["id"]: n for n in resolved["nodes"]}
    root = nodes[resolved["root"]]
    viewport = "native-viewport" in requested
    expected = set(requested)
    if viewport:
        expected.add("core-adapter")
    if "x11-tablet" in requested:
        expected.add("native-window-handle")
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "graph"))
    args = parser.parse_args()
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
        print(run(["cargo", "fmt", "--manifest-path", manifest, "--package", PACKAGE, "--", "--check"]), end="")
        print("Manifest and formatting passed. Dependency closure and native behavior are untested.")
    else:
        print("Offline host graphs resolved. Compile, link and native behavior are untested.")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, StopIteration, ValueError, subprocess.CalledProcessError) as exc:
        print(f"GPUI qualification failed: {exc}", file=sys.stderr)
        sys.exit(1)
