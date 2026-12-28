#!/usr/bin/env python3
"""Real tiny DEB plus isolated installed/removal pathname controls, no installation."""
from pathlib import Path
import runpy
import subprocess
import tempfile


def main():
    g = runpy.run_path(str(Path(__file__).with_name("deb-removal-inventory.py")))
    paths = ["/usr/bin/menrva", "/usr/share/doc/procraft/NOTICE",
             "/usr/share/icons/hicolor/256x256/apps/menrva.png",
             "/usr/share/doc/procraft/space name"]

    def refuses(fn):
        try:
            fn()
        except ValueError:
            return
        raise AssertionError("accepted invalid state")

    with tempfile.TemporaryDirectory(prefix="menrva-deb-removal-test-") as td:
        base = Path(td)
        stage, data = base / "stage", base / "installed"
        control = stage / "DEBIAN"
        control.mkdir(parents=True)
        (control / "control").write_text(
            "Package: procraft\nVersion: 1.0.0-1\nArchitecture: all\n"
            "Maintainer: fixture <fixture@example.invalid>\nDescription: test\n")
        for root in (stage, data):
            for name in paths:
                path = root / name.lstrip("/")
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(name)
        package = base / "fixture.deb"
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(stage),
                        str(package)], check=True, stdout=subprocess.DEVNULL)
        assert g["archive_leaves"](package) == set(paths)
        leaf, manifest = base / "leaves", base / "manifest"
        leaf.write_text("\n".join(paths) + "\n")
        manifest.write_text("/.\n/usr\n/usr/share\n" + "\n".join(paths) + "\n")
        assert g["verify_installed"](manifest, leaf, data) == set(paths)
        manifest.write_text("/.\n" + "\n".join(paths[:-1]) + "\n")
        refuses(lambda: g["verify_installed"](manifest, leaf, data))
        manifest.write_text("/.\n" + "\n".join(paths) + "\n")
        (data / paths[-1].lstrip("/")).unlink()
        refuses(lambda: g["verify_installed"](manifest, leaf, data))
        for name in paths[:-1]:
            (data / name.lstrip("/")).unlink()
        witness = data / "usr/share/doc/procraft/foreign.keep"
        witness.write_text("foreign")
        g["verify_absent"](leaf, data)
        for name in paths:
            path = data / name.lstrip("/")
            path.write_text("leftover")
            refuses(lambda: g["verify_absent"](leaf, data))
            path.unlink()
            path.symlink_to("/not-present-fixture")
            refuses(lambda: g["verify_absent"](leaf, data))
            path.unlink()
        assert witness.read_text() == "foreign"
        g["verify_absent"](leaf, data)
        for invalid in ("/usr/../foreign\n", "/usr/bin/menrva\n/usr/bin/menrva\n",
                        "/usr/bin/menrva", "/home/foreign\n"):
            leaf.write_text(invalid)
            refuses(lambda: g["verify_absent"](leaf, data))
    print("Synthetic DEB exact leaf inventory, two installed refusals, eight retained file/link "
          "refusals, four invalid manifests, and foreign witness passed.")


if __name__ == "__main__":
    main()
