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


def require(ok, message):
    if not ok:
        raise ValueError(message)


def run(args):
    print("+", *args, flush=True)
    return subprocess.check_output(args, cwd=ROOT, text=True)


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


def inspect_port(data, lock):
    require(Path(data["workspace_root"]).resolve() == PORT, "wrong workspace root")
    members = data["workspace_members"]
    require(len(members) == 1, "unexpected nested workspace members")
    packages = {p["id"]: p for p in data["packages"]}
    p = packages[members[0]]
    require(p["name"] == PACKAGE and p["publish"] == [], "expected a private GPUI shell")
    require(Path(p["manifest_path"]).resolve() == PORT / "Cargo.toml", "wrong manifest")
    deps = {d["name"]: d for d in p["dependencies"]}
    for name in GPUI:
        d = deps[name]
        require(d["req"] == "=0.3.0" and d["source"] == REGISTRY and not d["optional"],
                f"unreviewed source or version of {name}")
    platform = deps["gpui_platform"]
    require(not platform["uses_default_features"]
            and PLATFORM_FEATURES <= set(platform["features"]), "incomplete platform features")
    core = deps["menrva-core"]
    require(core["optional"] and Path(core["path"]).resolve() == ROOT / "crates/core"
            and "dep:menrva-core" in p["features"]["core-adapter"], "wrong core adapter path")
    require(any(t["kind"] == ["bin"] and t["name"] == PACKAGE for t in p["targets"])
            and any(t["kind"] == ["lib"] for t in p["targets"]), "missing application or library")
    require(any(r["name"] == PACKAGE and r["version"] == p["version"] for r in lock),
            "package absent from nested lock")
    return packages


def inspect_graph(data, packages, enabled, host):
    resolved = data["resolve"]
    require(resolved and resolved["root"] == data["workspace_members"][0], "missing root graph")
    nodes = {n["id"]: n for n in resolved["nodes"]}
    root = nodes[resolved["root"]]
    require(("core-adapter" in root["features"]) == enabled, "unexpected adapter feature")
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
    print("Resolved host", host, "adapter", enabled, "reachable", len(visited), "wgpu", wgpu)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "graph"))
    args = parser.parse_args()
    rust = run(["rustc", "-Vv"])
    print(rust.strip(), run(["cargo", "-V"]).strip(), sep="\n")
    host = next(line.removeprefix("host: ") for line in rust.splitlines() if line.startswith("host: "))
    manifest = str(PORT / "Cargo.toml")
    lock = get_lock()
    for enabled in (False, True):
        command = ["cargo", "metadata", "--manifest-path", manifest, "--frozen", "--format-version", "1"]
        command += ["--filter-platform", host] if args.mode == "graph" else ["--no-deps"]
        if enabled:
            command += ["--features", "core-adapter"]
        data = json.loads(run(command))
        packages = inspect_port(data, lock)
        if args.mode == "graph":
            inspect_graph(data, packages, enabled, host)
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
