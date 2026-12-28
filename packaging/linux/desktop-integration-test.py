#!/usr/bin/env python3
"""Real temporary XDG/GLib registration and launch test. No default handler set."""
import os, pathlib, shutil, stat, struct, subprocess, tempfile, time, zipfile, zlib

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
    def run_app(path, *args, extra_env=None):
        app_env = dict(env, APPIMAGE=str(path))
        app_env.update(extra_env or {})
        subprocess.run(["bash", str(stage / "AppRun"), *args], env=app_env, check=True, timeout=20)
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
    # Previously installed exact MIME data still supports a cache retry.
    # Removing this fixture's generated cache does not change its XML.
    mime_cache = data / "mime/mime.cache"
    mime_receipt = (mime.stat().st_ino, mime.stat().st_mtime_ns, mime.read_bytes())
    mime_cache.unlink()
    run_app(appimage, str(artwork))
    assert mime_cache.is_file()
    assert mime_receipt == (mime.stat().st_ino, mime.stat().st_mtime_ns, mime.read_bytes())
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
    # Each auxiliary asset has an independent ownership decision. All these
    # fixtures use a new XDG root, actual AppRun and actual desktop cache tools.
    bundled_mime = (HERE / "procraft.xml").read_bytes()
    custom_mime = bundled_mime.replace(b"Menrva Artwork", b"My custom artwork")
    assert custom_mime != bundled_mime

    # Synthetic valid single-pixel PNG distinct from either bundled icon.
    def png_chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    custom_icon = (b"\x89PNG\r\n\x1a\n" +
                   png_chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0)) +
                   png_chunk(b"IDAT", zlib.compress(b"\0\xe1\x43\x22\xff")) + png_chunk(b"IEND", b""))
    bundled_icon = icon.read_bytes()
    assert custom_icon != bundled_icon

    def receipt(path):
        st = path.lstat()
        if stat.S_ISLNK(st.st_mode):
            content = os.readlink(path)
        elif stat.S_ISREG(st.st_mode):
            content = path.read_bytes()
        else:
            assert stat.S_ISDIR(st.st_mode)
            content = sorted(p.name for p in path.iterdir())
        return (st.st_ino, st.st_mode, st.st_mtime_ns, content)

    def asset_paths(label):
        root = t / label
        targets = (root / "mime/packages/procraft.xml",
                   root / "icons/hicolor/32x32/apps/menrva.png",
                   root / "icons/hicolor/32x32/apps/procraft.png")
        for p in targets:
            p.parent.mkdir(parents=True, exist_ok=True)
        return root, targets

    def launch_assets(root, path=plain, **extra):
        direct.unlink(missing_ok=True)
        run_app(path, str(artwork), str(artwork2), extra_env=dict(XDG_DATA_HOME=str(root), **extra))
        assert direct.read_bytes() == b"\0".join(map(os.fsencode, [artwork, artwork2]))
        assert flavour_receipt.read_text() == "portable"
        registered = root / "applications/hex.vncvltvred.menrva-appimage.desktop"
        assert "X-Menrva-Portable-Registration=true" in registered.read_text().splitlines()
        assert not list(root.rglob("*.tmp.*"))
        assert existing.read_bytes() == chosen
        return registered

    # All three foreign regular files are preserved, with exact inode,
    # permissions, mtime and bytes. A pre-existing custom MIME cache must not
    # be rebuilt just because an unknown XML occupies our intended name.
    root, paths = asset_paths("custom-regular")
    for p, content in zip(paths, (custom_mime, custom_icon, custom_icon)):
        p.write_bytes(content); p.chmod(0o600)
    cached = root / "mime/mime.cache"
    cached.write_bytes(b"foreign cache receipt")
    os.utime(cached, (1, 1))
    before_assets = [receipt(p) for p in (*paths, cached)]
    registered = launch_assets(root)
    before_registration = registered.read_bytes()
    launch_assets(root, appimage)  # owned portable entry may move as before
    assert registered.read_bytes() != before_registration
    assert [receipt(p) for p in (*paths, cached)] == before_assets

    # Custom MIME and legacy icon do not prevent the missing Menrva icon from
    # being installed. Conversely a custom Menrva icon does not own the XML
    # or legacy icon path.
    root, paths = asset_paths("mixed-legacy")
    paths[0].write_bytes(custom_mime); paths[2].write_bytes(custom_icon)
    before_assets = [receipt(paths[0]), receipt(paths[2])]
    launch_assets(root)
    assert [receipt(paths[0]), receipt(paths[2])] == before_assets
    assert paths[1].read_bytes() == bundled_icon
    assert not (root / "mime/mime.cache").exists()
    root, paths = asset_paths("mixed-primary")
    paths[1].write_bytes(custom_icon)
    primary_before = receipt(paths[1])
    launch_assets(root)
    assert receipt(paths[1]) == primary_before and paths[2].read_bytes() == bundled_icon
    assert paths[0].read_bytes() == bundled_mime and (root / "mime/mime.cache").is_file()

    # Preserve live links, dangling links and links to directories without
    # replacing their names, modifying targets, or writing inside directories.
    root, paths = asset_paths("linked-assets")
    target_mime = t / "linked-custom.xml"; target_mime.write_bytes(custom_mime)
    absent_target = t / "dangling-custom.png"
    target_dir = t / "custom-icon-directory"; target_dir.mkdir()
    child = target_dir / "sentinel"; child.write_bytes(b"do not touch")
    paths[0].symlink_to(target_mime)
    paths[1].symlink_to(absent_target)
    paths[2].symlink_to(target_dir, target_is_directory=True)
    before_assets = [receipt(p) for p in (*paths, target_mime, target_dir, child)]
    launch_assets(root)
    assert before_assets == [receipt(p) for p in (*paths, target_mime, target_dir, child)]
    assert not absent_target.exists() and not (root / "mime/mime.cache").exists()
    root, paths = asset_paths("dangling-mime")
    dangling_mime = t / "absent-mime-target.xml"
    paths[0].symlink_to(dangling_mime)
    before_link = receipt(paths[0])
    launch_assets(root)
    assert receipt(paths[0]) == before_link and not dangling_mime.exists()
    assert all(p.read_bytes() == bundled_icon for p in paths[1:])

    # A foreign directory at an exact file name is not a target directory.
    root, paths = asset_paths("directory-assets")
    for p in paths[:2]:
        p.mkdir(); (p / "existing").write_bytes(b"foreign")
    before_assets = [receipt(p) for p in paths[:2]]
    launch_assets(root)
    assert before_assets == [receipt(p) for p in paths[:2]]
    assert all((p / "existing").read_bytes() == b"foreign" for p in paths[:2])
    assert paths[2].read_bytes() == bundled_icon

    # Simulate a different writer winning the absent-leaf publication race
    # and a filesystem refusing hard links. Wrap ONLY ln in this isolated PATH,
    # delegate all other calls including icon publication to the real command.
    mock_bin = t / "mock-bin"; mock_bin.mkdir()
    mock_ln = mock_bin / "ln"
    real_ln = shutil.which("ln"); assert real_ln
    mock_ln.write_text("""#!/usr/bin/env python3
import os, pathlib, sys
dest = pathlib.Path(sys.argv[-1])
if dest == pathlib.Path(os.environ["R89_TARGET"]):
    assert sys.argv[1:3] == ["-T", "--"]
    pathlib.Path(os.environ["R89_MARKER"]).write_text("called")
    if os.environ["R89_MODE"] == "late":
        with dest.open("xb") as f:
            f.write(pathlib.Path(os.environ["R89_FOREIGN"]).read_bytes())
    else:
        sys.exit(95)
os.execv(os.environ["R89_LN"], [os.environ["R89_LN"], *sys.argv[1:]])
""")
    mock_ln.chmod(0o755)
    competing = t / "competing.xml"; competing.write_bytes(custom_mime)
    for mode in ("late", "refused"):
        root, paths = asset_paths(f"publication-{mode}")
        marker = t / f"ln-{mode}"
        launch_assets(root, PATH=str(mock_bin) + os.pathsep + os.environ["PATH"],
                      R89_LN=real_ln, R89_TARGET=str(paths[0]), R89_MARKER=str(marker),
                      R89_FOREIGN=str(competing), R89_MODE=mode)
        assert marker.read_text() == "called"
        if mode == "late":
            assert paths[0].read_bytes() == custom_mime
        else:
            assert not paths[0].exists() and not paths[0].is_symlink()
        assert all(p.read_bytes() == bundled_icon for p in paths[1:])
        assert not (root / "mime/mime.cache").exists()

    # A late foreign writer at the menu leaf must win create-only publication;
    # refusal must not publish assets or interfere with direct app launch.
    for mode in ("late", "refused"):
        root, paths = asset_paths(f"menu-publication-{mode}")
        target = root / "applications/hex.vncvltvred.menrva-appimage.desktop"
        marker = t / f"menu-ln-{mode}"
        run_app(plain, str(artwork), extra_env={
            "XDG_DATA_HOME": str(root), "PATH": str(mock_bin)+os.pathsep+os.environ["PATH"],
            "R89_LN":real_ln, "R89_TARGET":str(target), "R89_MARKER":str(marker),
            "R89_FOREIGN":str(competing), "R89_MODE":mode})
        assert marker.read_text() == "called" and direct.read_bytes() == os.fsencode(artwork)
        if mode == "late":
            assert target.read_bytes() == custom_mime
        else:
            assert not target.exists() and not target.is_symlink()
        assert all(not p.exists() for p in paths) and not list(root.rglob("*.tmp.*"))

    # Competing replacement while preparing an owned, marked menu fails its
    # exact receipt check (even if a marker remains in the replacement).
    mock_chmod = mock_bin / "chmod"
    real_chmod = shutil.which("chmod"); assert real_chmod
    mock_chmod.write_text("""#!/usr/bin/env python3
import os, pathlib, sys
target = pathlib.Path(os.environ["MENU_TARGET"])
if sys.argv[-1].startswith(str(target)+".tmp."):
    displaced = target.with_name("original-portable")
    target.rename(displaced)
    target.write_bytes(pathlib.Path(os.environ["MENU_REPLACEMENT"]).read_bytes())
    pathlib.Path(os.environ["MENU_MARKER"]).write_text("replaced")
os.execv(os.environ["MENU_CHMOD"], [os.environ["MENU_CHMOD"], *sys.argv[1:]])
""")
    mock_chmod.chmod(0o755)
    root, paths = asset_paths("menu-marked-replacement")
    target = launch_assets(root, plain)
    original = target.read_bytes()
    replace = t / "other-marked-menu"
    replace.write_bytes(original+b"# unexpected independent marked owner\n")
    marker = t / "menu-replaced"
    run_app(appimage, str(artwork), extra_env={
        "XDG_DATA_HOME":str(root), "PATH":str(mock_bin)+os.pathsep+os.environ["PATH"],
        "MENU_TARGET":str(target), "MENU_REPLACEMENT":str(replace), "MENU_MARKER":str(marker),
        "MENU_CHMOD":real_chmod})
    assert marker.read_text()=="replaced" and target.read_bytes()==replace.read_bytes()
    assert target.with_name("original-portable").read_bytes()==original
    assert not list(root.rglob("*.tmp.*")) and direct.read_bytes()==os.fsencode(artwork)
    assert existing.read_bytes()==chosen

    # A foreign portable-menu path still prevents registration altogether;
    # the direct application launch is not affected.
    root, paths = asset_paths("foreign-menu-fresh")
    foreign_menu = root / "applications/hex.vncvltvred.menrva-appimage.desktop"
    foreign_menu.parent.mkdir()
    foreign_menu.write_text("[Desktop Entry]\nType=Application\nExec=/bin/true\n")
    foreign_before = receipt(foreign_menu)
    run_app(plain, str(artwork), extra_env={"XDG_DATA_HOME": str(root)})
    assert direct.read_bytes() == os.fsencode(artwork)
    assert receipt(foreign_menu) == foreign_before and all(not p.exists() for p in paths)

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

print("Native GLib Exec quoting, exact arguments, MIME lookup/cache retry, independent custom/linked assets, no-replace publication, direct launch and default untouched")
