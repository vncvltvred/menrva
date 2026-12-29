#!/usr/bin/env python3
import importlib.util
import gzip
import io
import json
from pathlib import Path
import tarfile
import tempfile

p = Path(__file__).with_name("prepare.py")
spec = importlib.util.spec_from_file_location("prepare", p)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
SOURCE = (p.parent.parent / "procraft.desktop").read_bytes()
ICON = b"${SNAP}/usr/share/icons/hicolor/256x256/apps/menrva.png"


def replace(source, old, new):
    assert source.count(old) == 1, old
    return source.replace(old, new)


def archive(directory, arch, desktop):
    directory.mkdir()
    root = f"menrva-1.2.3-linux-{arch}"
    path = directory / (root + ".tar.gz")
    sums = directory / "SHA256SUMS.txt"
    names = list(m.mapping()) + ["lib/procraft/libprocraft_web_view.so",
                                 "share/doc/procraft/papirus/README.md"]
    with tarfile.open(path, "w:gz") as tar:
        for name in names:
            if name == "share/applications/procraft.desktop":
                data = desktop
            else:
                data = bytearray(64)
                if name.startswith(("bin/", "lib/")):
                    data[:6] = b"\x7fELF\x02\x01"
                    data[18:20] = (183 if arch == "aarch64" else 62).to_bytes(2, "little")
            member = tarfile.TarInfo(root + "/" + name)
            member.size = len(data)
            tar.addfile(member, io.BytesIO(data))
    sums.write_text(m.digest(path) + "  " + path.name + "\n")
    return path, sums


def staged_desktop(out):
    return out / "payload/usr/share/applications/menrva.desktop"


def assert_primary_snapd_contract(data):
    # snapd wrappers/desktop.go filters exact key= prefixes and consumes
    # Exec/Icon without trimming the right-hand side. Check its relevant
    # input contract here, not a mock of the whole desktop installation.
    lines = data.split(b"\n")
    main = lines[lines.index(b"[Desktop Entry]") + 1:]
    stop = next((i for i, line in enumerate(main) if line.startswith(b"[")), len(main))
    main = main[:stop]
    for key, value in (
        (b"Type=", b"Application"), (b"Name=", b"Menrva"),
        (b"Exec=", b"menrva %F"), (b"Icon=", ICON),
        (b"StartupWMClass=", b"menrva_menrva"),
        (b"MimeType=", b"application/x-procraft;"),
    ):
        assert [line for line in main if line.startswith(key)] == [key + value]


def qualified(out, expected):
    r = json.loads((out / "snap/snapcraft.yaml").read_text())
    assert r["name"] == "menrva" and r["confinement"] == "strict" and r["grade"] == "devel"
    assert set(r["apps"]["menrva"]["plugs"]) == set(m.PLUGS) and "removable-media" not in m.PLUGS
    assert (out / "payload/bin/menrva").stat().st_mode & 0o111
    desktop = staged_desktop(out).read_bytes()
    assert desktop == expected
    assert_primary_snapd_contract(desktop)
    assert not (out / "payload/lib/procraft/libprocraft_web_view.so").exists()
    assert "$SNAP_USER_COMMON" in r["apps"]["menrva"]["environment"]["XDG_DATA_HOME"]


def assert_refused(directory, arch, desktop, reason):
    path, sums = archive(directory, arch, desktop)
    out = directory / "out"
    before = path.read_bytes(), sums.read_bytes()
    try:
        m.prepare("1.2.3", arch, path, sums, out)
    except ValueError as error:
        assert reason in str(error), (directory.name, error)
    else:
        raise AssertionError(f"invalid desktop source accepted: {directory.name}")
    # The existing preparation path retains its private staging on refusal;
    # no successful recipe/receipt is written and source bytes stay intact.
    assert not (out / "snap/snapcraft.yaml").exists()
    assert not (out / "source-receipt.json").exists()
    assert staged_desktop(out).read_bytes() == desktop
    assert (path.read_bytes(), sums.read_bytes()) == before


expected = replace(SOURCE, b"\nIcon=menrva\n", b"\nIcon=" + ICON + b"\n")
expected = replace(expected, b"\nStartupWMClass=ProCraft\n", b"\nStartupWMClass=menrva_menrva\n")
# Real standard delimiter whitespace, localization, comments, same key
# names in other groups, and an action whose Exec is identical to the main
# Exec. Only the primary known keys and same-source localized icon are
# normalized for snapd; unrelated extensions, comments and groups are exact.
decorated = (
    b"# Example Exec=menrva %F, Icon=menrva, StartupWMClass=ProCraft\n\n"
    b"[Desktop Entry]\nType = Application\nName = \tMenrva\n"
    + "Name[sr_RS.UTF-8@latin] = Slikarski atelje\nComment[ja] = \t絵画\u2028色\n".encode()
    + b"Comment = Preserve Icon=menrva\n"
    b"Exec \t= \tmenrva %F\nIcon\t=  menrva\nIcon[de] = menrva\n"
    b"StartupWMClass = ProCraft\nTryExec = menrva\nDBusActivatable = false\n"
    b"Terminal = false\nMimeType\t=  application/x-procraft;\nActions = Preview;\n"
    b"Keywords[de] = Farbe;Pinsel;\nKeywords = paint;draw;\n"
    b"X-Menrva-Note \t=  StartupWMClass=ProCraft; Icon=menrva\n"
    b"[Desktop Action Preview]\nName=Preview\nExec \t= \tmenrva %F\nIcon=menrva\n"
    b"[X-Menrva Study]\nExec=menrva %F\nIcon=menrva\n"
)
decorated_expected = (
    b"# Example Exec=menrva %F, Icon=menrva, StartupWMClass=ProCraft\n\n"
    b"[Desktop Entry]\nType=Application\nName=Menrva\n"
    + "Name[sr_RS.UTF-8@latin]=Slikarski atelje\nComment[ja]=絵画\u2028色\n".encode()
    + b"Comment=Preserve Icon=menrva\n"
    b"Exec=menrva %F\nIcon=" + ICON + b"\nIcon[de]=" + ICON + b"\n"
    b"StartupWMClass=menrva_menrva\nTryExec=menrva\nDBusActivatable=false\n"
    b"Terminal=false\nMimeType=application/x-procraft;\nActions=Preview;\n"
    b"Keywords[de]=Farbe;Pinsel;\nKeywords=paint;draw;\n"
    b"X-Menrva-Note \t=  StartupWMClass=ProCraft; Icon=menrva\n"
    b"[Desktop Action Preview]\nName=Preview\nExec \t= \tmenrva %F\nIcon=menrva\n"
    b"[X-Menrva Study]\nExec=menrva %F\nIcon=menrva\n"
)

visible_flags = b"Hidden = false\nNoDisplay\t=\tfalse\n"
visible_flags_expected = b"Hidden=false\nNoDisplay=false\n"
empty_exclusion = b"NotShowIn=\n"
whitespace_exclusion = b"NotShowIn = \t  \n"
# Restrictive text in a comment, an extension, or another group must not
# change the primary launcher's admission or be rewritten by the adapter.
visibility_groups = replace(decorated, b"[Desktop Action Preview]\nName=Preview\n",
                            b"# Hidden=true\nX-Menrva-Visibility=OnlyShowIn=GNOME;\n"
                            b"[Desktop Action Preview]\nName=Preview\n"
                            b"Hidden=true\nNoDisplay=true\nOnlyShowIn=KDE;\nNotShowIn=GNOME;\n")
visibility_groups_expected = replace(decorated_expected, b"[Desktop Action Preview]\nName=Preview\n",
                                     b"# Hidden=true\nX-Menrva-Visibility=OnlyShowIn=GNOME;\n"
                                     b"[Desktop Action Preview]\nName=Preview\n"
                                     b"Hidden=true\nNoDisplay=true\nOnlyShowIn=KDE;\nNotShowIn=GNOME;\n")

invalid = {
    "exec-extra": (replace(SOURCE, b"Exec=menrva %F\n", b"Exec=menrva %F --other\n"), "Exec"),
    "exec-value-foreign": (replace(SOURCE, b"Exec=menrva %F\n", b"Exec= \tother %F\n"), "Exec"),
    "exec-value-extra": (replace(SOURCE, b"Exec=menrva %F\n", b"Exec= \tmenrva %F --other\n"), "Exec"),
    "exec-double-space": (replace(SOURCE, b"Exec=menrva %F\n", b"Exec= \tmenrva  %F\n"), "Exec"),
    "exec-comment": (replace(SOURCE, b"Exec=menrva %F\n", b"# Exec=menrva %F\nExec=foreign %F\n"), "Exec"),
    "exec-extension": (replace(SOURCE, b"Exec=menrva %F\n", b"Exec=foreign %F\nX-Menrva-Note=Exec=menrva %F\n"), "Exec"),
    "exec-action": (replace(SOURCE, b"Exec=menrva %F\n", b"Actions=Preview;\n")
                    + b"[Desktop Action Preview]\nName=Preview\nExec=menrva %F\n", "Exec"),
    "icon-prefix": (replace(SOURCE, b"Icon=menrva\n", b"Icon=menrva-other\n"), "Icon"),
    "icon-trailing-space": (replace(SOURCE, b"Icon=menrva\n", b"Icon=menrva \n"), "Icon"),
    "icon-comment": (replace(SOURCE, b"Icon=menrva\n", b"Icon=foreign\n# Icon=menrva\n"), "Icon"),
    "icon-action": (replace(SOURCE, b"Icon=menrva\n", b"Actions=Preview;\n")
                    + b"[Desktop Action Preview]\nName=Preview\nExec=other\nIcon=menrva\n", "Icon"),
    "class-prefix": (replace(SOURCE, b"StartupWMClass=ProCraft\n", b"StartupWMClass=ProCraft-copy\n"), "StartupWMClass"),
    "class-missing": (replace(SOURCE, b"StartupWMClass=ProCraft\n", b""), "StartupWMClass"),
    "stale-name": (replace(SOURCE, b"Name=Menrva\n", b"Name=ProCraft\n"), "Name"),
    "wrong-type": (replace(SOURCE, b"Type=Application\n", b"Type=Link\n"), "Type"),
    "wrong-tryexec": (SOURCE + b"TryExec=procraft\n", "TryExec"),
    "dbus-bypass": (SOURCE + b"DBusActivatable=true\n", "DBusActivatable"),
    "hidden": (SOURCE + b"Hidden=true\n", "Hidden"),
    "no-display": (SOURCE + b"NoDisplay=true\n", "NoDisplay"),
    "hidden-uppercase": (SOURCE + b"Hidden=FALSE\n", "Hidden"),
    "hidden-trailing-space": (SOURCE + b"Hidden=false \n", "Hidden"),
    "no-display-legacy-zero": (SOURCE + b"NoDisplay=0\n", "NoDisplay"),
    "no-display-empty": (SOURCE + b"NoDisplay=\n", "NoDisplay"),
    "only-show": (SOURCE + b"OnlyShowIn=GNOME;KDE;\n", "OnlyShowIn"),
    "only-show-empty": (SOURCE + b"OnlyShowIn=\n", "OnlyShowIn"),
    "only-show-whitespace": (SOURCE + b"OnlyShowIn = \t \n", "OnlyShowIn"),
    "not-show": (SOURCE + b"NotShowIn=GNOME;\n", "NotShowIn"),
    "not-show-unterminated": (SOURCE + b"NotShowIn=KDE\n", "NotShowIn"),
    "not-show-empty-item": (SOURCE + b"NotShowIn=;\n", "NotShowIn"),
    "not-show-escaped-space": (SOURCE + b"NotShowIn=\\s\n", "NotShowIn"),
    "restricted-both": (SOURCE + b"OnlyShowIn=GNOME;\nNotShowIn=KDE;\n", "OnlyShowIn"),
    "localized-hidden": (SOURCE + b"Hidden=false\nHidden[fr]=true\n", "localized"),
    "localized-no-display": (SOURCE + b"NoDisplay=false\nNoDisplay[de]=false\n", "localized"),
    "localized-only-show": (SOURCE + b"OnlyShowIn[de]=GNOME;\n", "localized"),
    "localized-not-show": (SOURCE + b"NotShowIn=\nNotShowIn[ja]=GNOME;\n", "localized"),
    "duplicate-hidden": (SOURCE + b"Hidden=false\nHidden=true\n", "duplicate"),
    "duplicate-no-display": (SOURCE + b"NoDisplay=false\nNoDisplay=false\n", "duplicate"),
    "duplicate-not-show": (SOURCE + b"NotShowIn=\nNotShowIn=\n", "duplicate"),
    "missing-name": (replace(SOURCE, b"Name=Menrva\n", b""), "Name"),
    "wrong-case": (replace(SOURCE, b"Exec=menrva %F\n", b"exec=menrva %F\n"), "Exec"),
    "duplicate-exec": (SOURCE + b"Exec=foreign %F\n", "duplicate"),
    "duplicate-icon": (SOURCE + b"Icon=foreign\n", "duplicate"),
    "duplicate-class": (SOURCE + b"StartupWMClass=Other\n", "duplicate"),
    "duplicate-unrelated": (SOURCE + b"Comment=duplicate description\n", "duplicate"),
    "duplicate-main": (SOURCE + b"[Desktop Entry]\nX-Menrva-Note=duplicate group\n", "duplicate"),
    "duplicate-action": (decorated + b"[Desktop Action Preview]\nName=Second\n", "duplicate"),
    "duplicate-action-key": (replace(decorated, b"[Desktop Action Preview]\nName=Preview\n",
                                      b"[Desktop Action Preview]\nName=Preview\nName=Other\n"), "duplicate"),
    "localized-icon-foreign": (SOURCE + b"Icon[de]=different-icon\n", "localized"),
    "localized-exec": (SOURCE + b"Exec[de]=foreign %F\n", "localized"),
    "localized-missing-base": (SOURCE + b"X-Menrva-Alt[fr]=other\n", "localized"),
    "duplicate-locale": (SOURCE + b"Icon[de]=menrva\nIcon[de]=foreign\n", "duplicate"),
    "malformed-locale": (SOURCE + b"Icon[de@]=menrva\n", "malformed"),
    "malformed-group": (replace(SOURCE, b"[Desktop Entry]\n", b"[Desktop Entry\n"), "malformed"),
    "group-trailing-space": (replace(SOURCE, b"[Desktop Entry]\n", b"[Desktop Entry] \n"), "malformed"),
    "group-before-main": (b"[X-Menrva Study]\nValue=before\n" + SOURCE, "misplaced"),
    "missing-group": (replace(SOURCE, b"[Desktop Entry]\n", b""), "misplaced"),
    "malformed-key": (SOURCE + b"Bad Key=foo\n", "malformed"),
    "missing-delimiter": (SOURCE + b"BadLine\n", "malformed"),
    "leading-key-whitespace": (replace(SOURCE, b"Icon=menrva\n", b" Icon=menrva\n"), "whitespace"),
    "embedded-cr": (replace(SOURCE, b"Icon=menrva\n", b"Icon=menrva\rX\n"), "control"),
    "nul": (replace(SOURCE, b"Icon=menrva\n", b"Icon=menrva\0foreign\n"), "NUL"),
    "invalid-utf8": (SOURCE + b"X-Menrva-Note=\xff\n", "utf-8"),
}

with tempfile.TemporaryDirectory() as td:
    t = Path(td)
    cases = 0
    for arch in ("x86_64", "aarch64"):
        for label, desktop, adapted in (
            ("actual-portable", SOURCE, expected),
            ("standard-fields", decorated, decorated_expected),
            ("crlf", decorated.replace(b"\n", b"\r\n"), decorated_expected),
            ("no-final-lf", SOURCE.rstrip(b"\n"), expected.rstrip(b"\n")),
            ("exec-key-space", replace(SOURCE, b"Exec=menrva %F\n", b"Exec \t=menrva %F\n"), expected),
            ("exec-value-space", replace(SOURCE, b"Exec=menrva %F\n", b"Exec= \tmenrva %F\n"), expected),
            ("icon-key-space", replace(SOURCE, b"Icon=menrva\n", b"Icon \t=menrva\n"), expected),
            ("icon-value-space", replace(SOURCE, b"Icon=menrva\n", b"Icon= \tmenrva\n"), expected),
            ("visible-flags", SOURCE + visible_flags, expected + visible_flags_expected),
            ("empty-exclusion", SOURCE + empty_exclusion, expected + empty_exclusion),
            ("whitespace-exclusion", SOURCE + whitespace_exclusion, expected + empty_exclusion),
            ("other-group-visibility", visibility_groups, visibility_groups_expected),
        ):
            path, sums = archive(t / f"{arch}-{label}", arch, desktop)
            out = path.parent / "out"
            before = path.read_bytes(), sums.read_bytes()
            m.prepare("1.2.3", arch, path, sums, out)
            qualified(out, adapted)
            assert (path.read_bytes(), sums.read_bytes()) == before
            assert json.loads((out / "source-receipt.json").read_text())["sha256"] == m.digest(path)
            try:
                m.prepare("1.2.3", arch, path, sums, out)
            except ValueError:
                pass
            else:
                raise AssertionError("existing output replaced")
            sums.write_text("f" * 64 + "  " + path.name + "\n")
            destination = path.parent / "invalid-checksum"
            try:
                m.prepare("1.2.3", arch, path, sums, destination)
            except ValueError:
                pass
            else:
                raise AssertionError("bad checksum admitted")
            assert not destination.exists()
            cases += 1
        for label, (desktop, reason) in invalid.items():
            assert_refused(t / f"{arch}-{label}", arch, desktop, reason)
            cases += 1
print(f"Snap strict baseline: both architectures, {cases} actual prepare cases; "
      "only admitted main launcher fields rewritten, source/refusal receipts preserved.")

# Split at non-block and block boundaries within the logical TAR stream,
# including the second end block. Every member is independently compressed.
with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    for arch in ("x86_64", "aarch64"):
        path, sums = archive(root / (arch + "-control"), arch, SOURCE)
        raw = gzip.decompress(path.read_bytes())
        with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as tar:
            list(tar)
            end = tar.offset
        control = path.parent / "out"
        m.prepare("1.2.3", arch, path, sums, control)
        def tree(out):
            return {p.relative_to(out).as_posix(): (p.read_bytes(), p.stat().st_mode & 0o777)
                    for p in (out / "payload").rglob("*") if p.is_file()}
        for label, cuts in (("header", [257]), ("payload", [550, 1799]),
                            ("block", [1024, 4096]), ("end", [end + 512])):
            candidate, receipt = archive(root / (arch + "-" + label), arch, SOURCE)
            points = [0, *cuts, len(raw)]
            candidate.write_bytes(b"".join(gzip.compress(raw[a:b], mtime=0)
                                             for a, b in zip(points, points[1:])))
            receipt.write_text(m.digest(candidate) + "  " + candidate.name + "\n")
            out = candidate.parent / "out"
            m.prepare("1.2.3", arch, candidate, receipt, out)
            qualified(out, expected)
            assert tree(out) == tree(control), (arch, label)
            assert json.loads((out / "source-receipt.json").read_text())["sha256"] == m.digest(candidate)
print("Snap extraction preserves exact recipe payload for eight valid split-member controls.")
