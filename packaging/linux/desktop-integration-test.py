#!/usr/bin/env python3
"""Real temporary XDG/GLib registration and launch test. No default handler set."""
import os, pathlib, shutil, subprocess, tempfile, time, zipfile

HERE = pathlib.Path(__file__).resolve().parent
TOOLS = ("gio", "desktop-file-validate", "update-mime-database", "update-desktop-database")
for tool in TOOLS:
    if shutil.which(tool) is None:
        raise SystemExit(f"required native integration tool missing: {tool}")

with tempfile.TemporaryDirectory(prefix="procraft-xdg-") as tmp:
    t = pathlib.Path(tmp)
    stage = t / "packaged"
    (stage / "usr/bin").mkdir(parents=True)
    (stage / "usr/share/mime/packages").mkdir(parents=True)
    (stage / "usr/share/icons/hicolor/32x32/apps").mkdir(parents=True)
    shutil.copyfile(HERE / "AppRun", stage / "AppRun")
    shutil.copyfile(HERE / "procraft.desktop", stage / "procraft.desktop")
    shutil.copyfile(HERE / "procraft.xml", stage / "usr/share/mime/packages/procraft.xml")
    # Native source icon existence and byte preservation. Use actual repo asset.
    icon = HERE.parent.parent / "assets/app-icon/hicolor/32x32/apps/menrva.png"
    shutil.copyfile(icon, stage / "usr/share/icons/hicolor/32x32/apps/menrva.png")
    shutil.copyfile(icon, stage / "usr/share/icons/hicolor/32x32/apps/procraft.png")
    home = t / "home"; home.mkdir()
    data = t / "data"; data.mkdir()
    config = t / "config"; config.mkdir()
    existing = config / "mimeapps.list"
    chosen = b"[Default Applications]\napplication/x-procraft=other-painter.desktop;\n"
    existing.write_bytes(chosen)
    (data / "applications").mkdir()
    (data / "applications/other-painter.desktop").write_text(
        "[Desktop Entry]\nType=Application\nName=Other Painter\nExec=/bin/true %F\nMimeType=application/x-procraft;\n")
    direct = t / "direct-receipt"
    flavour_receipt = t / "flavour-receipt"
    launched = t / "launch-receipt"
    env = dict(os.environ, HOME=str(home), XDG_DATA_HOME=str(data),
               XDG_CONFIG_HOME=str(config), LC_ALL="C.UTF-8", PROCRAFT_TEST_DIRECT=str(direct),
               PROCRAFT_TEST_LAUNCH=str(launched), MENRVA_TEST_FLAVOUR=str(flavour_receipt))
    stage_exe = stage / "usr/bin/menrva"
    stage_exe.write_text("#!/usr/bin/env python3\nimport os,sys,pathlib\npathlib.Path(os.environ['PROCRAFT_TEST_DIRECT']).write_bytes(b'\\0'.join(os.fsencode(v) for v in sys.argv[1:]))\npathlib.Path(os.environ['MENRVA_TEST_FLAVOUR']).write_text(os.environ.get('MENRVA_WINDOW_FLAVOUR',''))\n")
    stage_exe.chmod(0o755)
    compatibility = stage / "usr/bin/procraft"
    shutil.copyfile(HERE / "procraft-launch", compatibility); compatibility.chmod(0o755)
    appimage = t / "Menrva & | quote\" ' \\ $ BACKTICK %% %f Ω.AppImage"
    # Literal backtick separate for readability in this source.
    appimage = appimage.with_name(appimage.name.replace("BACKTICK", chr(96)))
    appimage.write_text("#!/usr/bin/env python3\nimport os,sys,pathlib\npathlib.Path(os.environ['PROCRAFT_TEST_LAUNCH']).write_bytes(b'\\0'.join(os.fsencode(v) for v in sys.argv[1:]))\n")
    appimage.chmod(0o755)
    artwork = t / "actual artwork & %f.procraft"
    artwork2 = t / "another ' file.procraft"
    # A genuine ZIP container with a native extension, not a claim of an
    # admitted artwork/document. MIME association concerns just this file.
    for file in (artwork, artwork2):
        with zipfile.ZipFile(file, "w") as archive:
            archive.writestr("association-fixture.txt", "not an artwork")
    def run_app(path, *args):
        subprocess.run(["bash", str(stage / "AppRun"), *args], env=dict(env, APPIMAGE=str(path)), check=True, timeout=20)
    run_app(appimage, str(artwork))
    assert direct.read_bytes() == os.fsencode(artwork)
    assert flavour_receipt.read_text() == "portable"
    # Historical executable name, including through an external symlink,
    # resolves the real package-owned sibling with exact quoting.
    legacy = t / "legacy command"; legacy.symlink_to(compatibility)
    for command in (compatibility, legacy):
        direct.unlink()
        subprocess.run([str(command), str(artwork), str(artwork2)], env=env, check=True, timeout=10)
        assert direct.read_bytes() == b"\0".join(map(os.fsencode, [artwork, artwork2]))
    menu = data / "applications/hex.vncvltvred.menrva-appimage.desktop"
    mime = data / "mime/packages/procraft.xml"
    assert mime.read_bytes() == (HERE / "procraft.xml").read_bytes()
    assert "Name=Menrva" in menu.read_text().splitlines(), "brand display, separate portable desktop identity"
    assert "StartupWMClass=hex.vncvltvred.menrva-appimage" in menu.read_text().splitlines()
    for installed_icon in ("menrva.png", "procraft.png"):
        assert (data / "icons/hicolor/32x32/apps" / installed_icon).read_bytes() == icon.read_bytes()
    assert existing.read_bytes() == chosen
    defaults = subprocess.check_output(["gio", "mime", "application/x-procraft"], env=env, text=True)
    assert "Default application for “application/x-procraft”: other-painter.desktop" in defaults or (
        "Default application for" in defaults and "other-painter.desktop" in defaults.splitlines()[0]), defaults
    subprocess.run(["desktop-file-validate", str(menu)], env=env, check=True, timeout=10)
    # GLib uses the actual Desktop Entry parser and process launch: a shell
    # imitation would miss the percent-field and value-unescaping rules.
    subprocess.run(["gio", "launch", str(menu), str(artwork), str(artwork2)], env=env, check=True, timeout=10)
    for _ in range(100):
        if launched.is_file(): break
        time.sleep(.05)
    assert launched.read_bytes() == b"\0".join(map(os.fsencode, [artwork, artwork2]))
    typ = subprocess.check_output(["gio", "info", "-a", "standard::content-type", str(artwork)], env=env, text=True)
    assert "standard::content-type: application/x-procraft" in typ, typ
    before = (menu.stat().st_ino, menu.stat().st_mtime_ns, menu.read_bytes(), mime.stat().st_mtime_ns)
    run_app(appimage, str(artwork2))
    assert before == (menu.stat().st_ino, menu.stat().st_mtime_ns, menu.read_bytes(), mime.stat().st_mtime_ns)
    # Refuse paths that the desktop specification can't represent as an
    # executable. They still launch when opened directly; old valid menu
    # and explicit user choice are not touched.
    for name in ("bad=path.AppImage", "bad\npath.AppImage"):
        outsider = t / name
        shutil.copyfile(appimage, outsider); outsider.chmod(0o755)
        run_app(outsider, str(artwork))
        assert direct.read_bytes() == os.fsencode(artwork)
        assert menu.read_bytes() == before[2]
    # A legacy desktop file and a user's default association remain untouched.
    # A new native launcher no longer shares the portable registration ID.
    old = data / "applications/procraft.desktop"
    old.write_text("[Desktop Entry]\nType=Application\nName=Native or legacy Menrva\nExec=/bin/true %F\nMimeType=application/x-procraft;\n")
    foreign = old.read_bytes()
    plain = t / "Valid New.AppImage"
    shutil.copyfile(appimage, plain); plain.chmod(0o755)
    launched.unlink(); run_app(plain, str(artwork))
    assert old.read_bytes() == foreign
    subprocess.run(["gio", "launch", str(menu), str(artwork)], env=env, check=True, timeout=10)
    for _ in range(100):
        if launched.is_file(): break
        time.sleep(.05)
    assert launched.read_bytes() == os.fsencode(artwork)
    assert existing.read_bytes() == chosen
    # Foreign content at the modern path, including symlinks, is not ours.
    target = t / "foreign-menu-target"; target.write_text("leave untouched")
    menu.unlink(); menu.symlink_to(target)
    run_app(appimage, str(artwork))
    assert menu.is_symlink() and target.read_text() == "leave untouched"
    menu.unlink();menu.write_text("[Desktop Entry]\nType=Application\nName=Foreign owner\nExec=/bin/true\n")
    foreign_modern=menu.read_bytes()
    run_app(appimage,str(artwork))
    assert menu.read_bytes()==foreign_modern and old.read_bytes()==foreign
    assert not list(data.rglob("*.tmp.*")), "no temporary registration debris"

print("Native GLib Exec quoting, actual file arguments, MIME lookup, atomic XDG update, default untouched")
