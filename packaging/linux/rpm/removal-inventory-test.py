#!/usr/bin/env python3
"""Offline RPM query and removal controls; no RPM transaction or installation."""
import importlib.util
from pathlib import Path
import subprocess
import tempfile
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("rpm_inventory", Path(__file__).with_name("removal-inventory.py"))
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
entries = {"/usr/share/doc/menrva": 0o40755, "/usr/bin/menrva": 0o100755,
           "/usr/share/doc/menrva/NOTICE": 0o100644,
           "/usr/share/icons/hicolor/256x256/apps/menrva.png": 0o100644}
rows = m.encode(entries)
assert m.parse(rows) == entries


def refuse(fn):
    try:
        fn()
    except (ValueError, subprocess.CalledProcessError):
        return
    raise AssertionError("invalid RPM state accepted")


with patch.object(m, "query", return_value=rows) as query:
    assert m.from_archive("fixture.rpm") == entries
    query.assert_called_once_with(["-qp", "--qf", m.FILE_QUERY, "fixture.rpm"])
with tempfile.TemporaryDirectory() as td:
    base = Path(td)
    for name in m.leaves(entries):
        path = base / name.lstrip("/")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("fixture")
    with patch.object(m, "query", return_value=rows) as query:
        m.verify_installed(entries, "menrva", base)
        query.assert_called_once_with(["-q", "--qf", m.FILE_QUERY, "menrva"])
    missing = m.encode({name: mode for name, mode in entries.items() if not name.endswith("NOTICE")})
    with patch.object(m, "query", return_value=missing):
        refuse(lambda: m.verify_installed(entries, "menrva", base))
    notice = base / "usr/share/doc/menrva/NOTICE"
    notice.unlink()
    with patch.object(m, "query", return_value=rows):
        refuse(lambda: m.verify_installed(entries, "menrva", base))
    notice.write_text("fixture")
    for name in m.leaves(entries):
        (base / name.lstrip("/")).unlink()
    foreign = base / "usr/share/doc/menrva/foreign"
    foreign.write_text("unchanged")
    m.verify_absent(entries, base)
    for name in m.leaves(entries):
        path = base / name.lstrip("/")
        path.write_text("leftover")
        refuse(lambda: m.verify_absent(entries, base))
        path.unlink()
        path.symlink_to("/absent-target")
        refuse(lambda: m.verify_absent(entries, base))
        path.unlink()
    assert foreign.read_text() == "unchanged"
    main, web = base / "main.tsv", base / "web.tsv"
    main.write_text(rows)
    web.write_text(m.encode({"/usr/lib64/menrva/libprocraft_web_view.so": 0o100755}))
    m.main(["disjoint", str(main), str(web)])
    web.write_text(m.encode({"/usr/bin/menrva": 0o100755}))
    refuse(lambda: m.main(["disjoint", str(main), str(web)]))

with patch.object(m, "query", return_value="rpm\nother\n"):
    m.database_absent("menrva")
for value in ("rpm\nmenrva\n", "", "rpm\n\n"):
    with patch.object(m, "query", return_value=value):
        refuse(lambda: m.database_absent("menrva"))
with patch.object(m, "query", side_effect=subprocess.CalledProcessError(1, "rpm")):
    refuse(lambda: m.database_absent("menrva"))
for invalid in (rows+rows, "/usr/../evil\t33188\n", "/home/other\t33188\n",
                "/usr/bin/menrva\t1\n", "/usr/dir\t16877\n", rows.rstrip()):
    refuse(lambda: m.parse(invalid))
print("RPM exact query, six malformed manifests, four database refusals, two installed refusals, "
      "six retained leaves/links, disjoint-pair control and preserved foreign file passed.")
