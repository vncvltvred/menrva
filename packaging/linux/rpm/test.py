#!/usr/bin/env python3
"""Offline input and output admission; cannot certify a native RPM transaction."""
import gzip, importlib.util, io, subprocess, sys, tarfile, tempfile
from pathlib import Path
from unittest.mock import patch
spec=importlib.util.spec_from_file_location("build",Path(__file__).with_name("build.py"))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)

with tempfile.TemporaryDirectory() as temp:
    t=Path(temp);root="menrva-1.2.3-beta.2-linux-x86_64";archive=t/(root+".tar.gz");sums=t/"SHA256SUMS.txt"
    names=["bin/menrva","lib/procraft/libprocraft_web_view.so","share/applications/procraft.desktop","share/mime/packages/procraft.xml","share/doc/procraft/papirus/README.md"]
    names += ["share/doc/procraft/"+x for x in ("LICENSE-MIT","LICENSE-APACHE","NOTICE","ATTRIBUTION.md")]
    names += [f"share/icons/hicolor/{n}x{n}/apps/menrva.png" for n in m.EDGES]
    def create(extra=None, wrong=False, missing=False, link=False):
        with tarfile.open(archive,"w:gz") as a:
            for n in names:
                if missing and n=="bin/menrva":continue
                data=bytearray(64)
                if n.startswith(("bin/","lib/")):
                    data[:6]=b"\x7fELF\x02\x01";data[18:20]=(183 if wrong else 62).to_bytes(2,"little")
                info=tarfile.TarInfo(root+"/"+n);info.size=len(data);a.addfile(info,io.BytesIO(data))
            if extra:
                info=tarfile.TarInfo(extra)
                if link:info.type=tarfile.SYMTYPE;info.linkname="/etc/passwd"
                a.addfile(info)
    version="1.2.3-beta.2"
    assert m.version_info(version)=="1.2.3~beta.2"
    for invalid in ("../1.2.3","1.2.3%{name}","1.2.3+metadata"):
        try:m.version_info(invalid)
        except ValueError:pass
        else:raise AssertionError(invalid)
    create()
    sums.write_text(m.digest(archive)+"  "+archive.name+"\n")
    assert m.checksum(sums,archive)==m.digest(archive)
    assert m.inspect(archive,version,"x86_64")==set(names)
    original=sums.read_text();sums.write_text(original+original)
    try:m.checksum(sums,archive)
    except ValueError:pass
    else:raise AssertionError("duplicate accepted")
    for args in ({"wrong":True},{"missing":True},{"extra":root+"/../evil"},{"extra":root+"/bin/menrva"},{"extra":root+"/foreign","link":True}):
        create(**args)
        try:m.inspect(archive,version,"x86_64")
        except ValueError:pass
        else:raise AssertionError(args)
    print("RPM input admission: archive digest, version, architecture, duplicate, traversal, required paths and symlinks checked.")
    # A producer could have published a correct checksum for corrupt compressed
    # bytes. The consumer must refuse those bytes independently of SHA admission.
    create()
    valid = archive.read_bytes()
    raw = gzip.decompress(valid)
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as tar:
        list(tar)
        end = tar.offset
    for corrupt in (
        valid[:-8], valid[:-1], valid[:-8]+bytes([valid[-8]^1])+valid[-7:],
        valid+b"trailing-garbage",
        gzip.compress(raw[:end], mtime=0), gzip.compress(raw[:end+512], mtime=0),
        gzip.compress(raw[:end]+b"X"+raw[end+1:], mtime=0),
        gzip.compress(raw[:end+1024]+b"X"+raw[end+1025:], mtime=0),
        gzip.compress(raw[:end]+b"\0"*(1024**2+1024), mtime=0),
    ):
        archive.write_bytes(corrupt)
        sums.write_text(m.digest(archive)+"  "+archive.name+"\n")
        assert m.checksum(sums,archive)==m.digest(archive)
        try:m.inspect(archive,version,"x86_64")
        except (ValueError,OSError,EOFError,tarfile.TarError):pass
        else:raise AssertionError("corrupt release framing accepted despite exact bytes")
    print("Nine corrupt framing/budget cases refused despite matching published checksum.")


    # Model RPM's documented header query format, not fabricated RPM archives.
    # Exercise the actual preflight, build invocation, complete-pair verification
    # and output publication code with an offline producer and synthetic files.
    create()
    sums.write_text(m.digest(archive)+"  "+archive.name+"\n")
    v=m.version_info(version)
    query_format=r"%{NAME}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}\t%{ARCH}\n"
    def row(name, release, arch="x86_64", ver=v, epoch="0"):
        return (name, epoch, ver, release, arch)
    def encode(*rows):
        return "".join("\t".join(fields)+"\n" for fields in rows)
    def pair(release, arch="x86_64"):
        return [row(name, release, arch) for name in ("menrva", "menrva-webview")]
    def artifact(fields, filename=None):
        name, _, ver, rel, arch=fields
        return (filename or f"{name}-{ver}-{rel}.{arch}.rpm", encode(fields))
    def attempt(label, expected, produced, success=False, preflight_failure=False):
        out=t/label
        options=None
        built=False
        spec_path=str(Path(m.__file__).with_name("menrva.spec"))
        def query(command, **kwargs):
            nonlocal options
            assert kwargs == {"text": True}
            if command[0]=="rpmspec":
                assert options is None and not built
                assert command[:5]==["rpmspec","-q","--rpms","--qf",query_format]
                assert command[-1]==spec_path
                options=command[5:-1]
                assert options[:3]==["--target","x86_64","--define"]
                assert options[3].startswith("_topdir ")
                assert options[4:]==["--define",f"artifact_version {version}","--define",
                                     "artifact_arch x86_64","--define",f"package_version {v}"]
                if isinstance(expected,Exception): raise expected
                return expected
            assert built and command[:4]==["rpm","-qp","--qf",query_format]
            result=dict(produced)[Path(command[-1]).name]
            if isinstance(result,Exception): raise result
            return result
        def build(command, **kwargs):
            nonlocal built
            assert not built and options is not None and kwargs=={"check":True}
            assert command==["rpmbuild","-bb",*options,spec_path]
            rpms=Path(options[3][len("_topdir "):])/"RPMS"/"x86_64"
            rpms.mkdir()
            for filename,_ in produced:
                (rpms/filename).write_bytes(filename.encode())
            built=True
        argv=["build.py","--version",version,"--arch","x86_64","--archive",str(archive),
              "--checksums",str(sums),"--out",str(out)]
        with patch.object(sys,"argv",argv), patch.object(m.platform,"machine",return_value="x86_64"), \
             patch.object(m.subprocess,"check_output",side_effect=query), \
             patch.object(m.subprocess,"run",side_effect=build):
            try:
                m.main()
            except (ValueError, subprocess.CalledProcessError):
                assert not success,label
                assert built == (not preflight_failure),label
                assert out.is_dir() and not list(out.iterdir()),label
            else:
                assert success and built,label
                assert {p.name for p in out.iterdir()}=={name for name,_ in produced},label
                assert all((out/name).read_bytes()==name.encode() for name,_ in produced),label
    argv=["build.py","--version",version,"--arch","x86_64","--archive",str(archive),
          "--checksums",str(sums),"--check"]
    with patch.object(sys,"argv",argv), patch.object(m.subprocess,"check_output") as query, \
         patch.object(m.subprocess,"run") as build:
        m.main()
        query.assert_not_called(); build.assert_not_called()
    cases=0
    for rel in ("1", "1.fc43", "1.lp156"):
        fields=pair(rel)
        attempt("good-"+rel,encode(*fields),[artifact(x) for x in fields],success=True)
        cases+=1
    fields=pair("1.fc43"); expected=encode(*fields); good=[artifact(x) for x in fields]
    for label, produced in {
        # A nonzero epoch changes upgrade ordering without changing any
        # of the otherwise-correct versioned artifact names.
        "wrong-epoch-both":[artifact(row(name,"1.fc43",epoch="1")) for name in m.RPM_NAMES],
        "wrong-epoch-webview":[good[0],artifact(row("menrva-webview","1.fc43",epoch="1"))],
        "wrong-epoch-main":[artifact(row("menrva","1.fc43",epoch="99")),good[1]],
        "missing-epoch":[good[0],artifact(row("menrva-webview","1.fc43",epoch=""))],
        "unavailable-epoch":[good[0],artifact(row("menrva-webview","1.fc43",epoch="(none)"))],
        "malformed-epoch":[good[0],artifact(row("menrva-webview","1.fc43",epoch="-1"))],
        "wrong-release-both":[artifact(x) for x in pair("999.fc43")],
        "wrong-release-webview":[good[0],artifact(row("menrva-webview","1.fc42"))],
        "wrong-basename":[good[0],artifact(fields[1],"unexpected.rpm")],
        "wrong-release-filename":[good[0],artifact(fields[1],"menrva-webview-"+v+"-1.fc42.x86_64.rpm")],
        "wrong-arch":[good[0],artifact(row("menrva-webview","1.fc43","aarch64"))],
        "wrong-version":[good[0],artifact(row("menrva-webview","1.fc43",ver="1.2.2"))],
        "foreign-name":[good[0],artifact(row("foreign","1.fc43"))],
        "duplicate-header":[good[0],artifact(fields[0],"second.rpm")],
        "incomplete":good[:1],
        "extra":good+[artifact(row("foreign","1.fc43"))],
        "empty-header":[good[0],(good[1][0],"")],
        "malformed-header":[good[0],(good[1][0],"menrva-webview\t1.2.3\n")],
        "multiple-headers":[good[0],(good[1][0],expected)],
        "failed-query":[good[0],(good[1][0],subprocess.CalledProcessError(1,"rpm"))],
    }.items():
        attempt(label,expected,produced)
        cases+=1
    for label, invalid in {
        "spec-nonzero-epoch":encode(*(row(name,"1.fc43",epoch="1") for name in m.RPM_NAMES)),
        "spec-mismatched-epoch":encode(fields[0],row("menrva-webview","1.fc43",epoch="1")),
        "spec-missing-epoch":encode(fields[0],row("menrva-webview","1.fc43",epoch="")),
        "spec-unavailable-epoch":encode(fields[0],row("menrva-webview","1.fc43",epoch="(none)")),
        "spec-mismatched-release":encode(fields[0],row("menrva-webview","1.fc42")),
        "spec-bad-release":encode(*pair("../bad")),
        "spec-wrong-arch":encode(*pair("1.fc43","aarch64")),
        "spec-wrong-version":encode(fields[0],row("menrva-webview","1.fc43",ver="1.2.2")),
        "spec-duplicate":encode(fields[0],fields[0]),
        "spec-incomplete":encode(fields[0]),
        "spec-extra":encode(*fields,row("foreign","1.fc43")),
        "spec-malformed":"not a header\n",
        "spec-empty":"",
        "spec-query-failed":subprocess.CalledProcessError(1,"rpmspec"),
    }.items():
        attempt(label,invalid,good,preflight_failure=True)
        cases+=1
    # Exercise the other supported native target's exact architecture and
    # expected basename without pretending the x86 fixture is an ARM RPM.
    arm=pair("1","aarch64")
    options=["--target","aarch64"]
    spec_path=Path(m.__file__).with_name("menrva.spec")
    with patch.object(m.subprocess,"check_output",return_value=encode(*arm)) as query:
        assert m.expected_release(spec_path,options,v,"aarch64")=="1"
        query.assert_called_once_with(["rpmspec","-q","--rpms","--qf",query_format,*options,str(spec_path)],text=True)
    arm_files=[Path(artifact(x)[0]) for x in arm]
    with patch.object(m.subprocess,"check_output",side_effect=[encode(x) for x in arm]):
        m.verify_rpm_pair(arm_files,v,"1","aarch64")
    print(f"RPM output admission: {cases} mocked producer/receipt cases and aarch64 query/name controls passed.")

subprocess.run([sys.executable, "-B", str(Path(__file__).with_name("removal-inventory-test.py"))], check=True)

# Exercise the actual installed-identity shell helper with isolated RPM
# subprocesses. Matching stdout alone cannot authenticate a failed query.
with tempfile.TemporaryDirectory(prefix="menrva-rpm-identity-") as td:
    import os
    base = Path(td)
    stub = base / "rpm"
    stub.write_text("""#!/bin/sh
test "$#" -eq 4 && test "$1" = -q && test "$2" = --qf || exit 96
test "$4" = "$FIXTURE_NAME" || exit 97
if [ "$MODE" = wrong ]; then
    printf 'different header\n'
else
    printf '%s\n' "$FIXTURE_HEADER"
fi
[ "$MODE" != failed ] || exit 2
""")
    stub.chmod(0o755)
    helper = Path(__file__).with_name("identity.sh")
    for name in ("menrva", "menrva-webview"):
        receipt = f"{name} 0 1.2.3 1.fc43 x86_64"
        for mode in ("exact", "wrong", "failed"):
            env = dict(os.environ, PATH=str(base)+os.pathsep+os.environ["PATH"],
                       MODE=mode, FIXTURE_NAME=name, FIXTURE_HEADER=receipt)
            result = subprocess.run(
                ["bash", "-c", 'set -e; . "$1"; rpm_identity_matches "$2" "$3" "$4"',
                 "fixture", str(helper), name, receipt, r"%{NAME} %{EPOCHNUM} %{VERSION} %{RELEASE} %{ARCH}\n"],
                env=env, capture_output=True, text=True)
            assert (result.returncode == 0) == (mode == "exact"), (name, mode, result.stderr)
    print("RPM installed identity: both exact headers accepted; matching-but-failed and wrong-header queries refused.")
