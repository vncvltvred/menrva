#!/usr/bin/env python3
"""Actual optional-strip shell gate; all candidate writes are synthetic."""
import os
from pathlib import Path
import subprocess
import tempfile

recipe=Path(__file__).with_name("package.sh").read_text()
start=recipe.index("strip_candidate() {")
end=recipe.index("\ninstall -Dm755",start)
gate=recipe[start:end]
with tempfile.TemporaryDirectory() as td:
    root=Path(td)
    for role, mode, flag in (("app",0o755,()),("webview",0o644,("--strip-unneeded",))):
        for scenario in ("missing","partial-failure","empty-success","symlink-success","success","plain-success","short-success","wrong-machine","wrong-type","wrong-class","wrong-version"):
            case=root/(role+"-"+scenario);case.mkdir()
            work=case/"work";work.mkdir()
            original=work/role
            header=bytearray(64);header[:7]=b"\x7fELF\x02\x01\x01"
            header[16:18]=(2 if role=="app" else 3).to_bytes(2,"little")
            header[18:20]=(62).to_bytes(2,"little")
            header[20:24]=(1).to_bytes(4,"little")
            original_bytes=bytes(header)+b"original admitted bytes"
            original.write_bytes(original_bytes);original.chmod(mode)
            bins=case/"bin";bins.mkdir()
            # Explicitly shield the host's real strip when simulating absence.
            mock=bins/"strip"
            if scenario!="missing":
                mock.write_text("""#!/bin/bash
set -eu
candidate="${@: -1}"
[[ "$candidate" == "$WORK"/.strip.* ]] || exit 99
[[ "$#" == "$MOCK_ARG_COUNT" ]] || exit 98
if [[ "$#" == 2 ]]; then [[ "$1" == --strip-unneeded ]] || exit 97; fi
case "$SCENARIO" in
  partial-failure) printf 'partial bytes' >"$candidate"; exit 7 ;;
  empty-success) : >"$candidate" ;;
  symlink-success) rm -- "$candidate"; ln -s -- "$MOCK_FOREIGN" "$candidate" ;;
  success) truncate -s 64 "$candidate"; printf 'qualified stripped bytes' >>"$candidate"; chmod 0777 "$candidate" ;;
  short-success) printf short >"$candidate" ;;
  wrong-machine) printf '\267\000' | dd of="$candidate" bs=1 seek=18 conv=notrunc status=none ;;
  wrong-type) printf '\001\000' | dd of="$candidate" bs=1 seek=16 conv=notrunc status=none ;;
  wrong-class) printf '\001' | dd of="$candidate" bs=1 seek=4 conv=notrunc status=none ;;
  wrong-version) printf '\002' | dd of="$candidate" bs=1 seek=20 conv=notrunc status=none ;;
  plain-success) : ;;
esac
""")
                mock.chmod(0o755)
            else:
                for op in ("mktemp","cp","test","chmod","mv","rm","python3"):
                    target=Path("/usr/bin")/op
                    if target.exists():(bins/op).symlink_to(target)
            foreign=case/"foreign";foreign.write_bytes(b"foreign")
            env=dict(os.environ,WORK=str(work),HERE=str(Path(__file__).parent),ARCH="x86_64",SCENARIO=scenario,MOCK_ARG_COUNT=str(1+len(flag)),
                     MOCK_FOREIGN=str(foreign),PATH=str(bins) if scenario=="missing" else str(bins)+os.pathsep+os.defpath)
            result=subprocess.run(["/bin/bash","-euo","pipefail","-c",gate+'\nstrip_candidate "$@"',"bash",str(original),role,*flag],env=env,capture_output=True,text=True)
            assert result.returncode==0,(role,scenario,result.stdout,result.stderr)
            expected=bytes(header)+b"qualified stripped bytes" if scenario=="success" else original_bytes
            assert original.read_bytes()==expected and original.stat().st_mode&0o777==mode
            assert foreign.read_bytes()==b"foreign" and not list(work.glob(".strip.*"))
print("Twenty-two actual isolated optional-strip candidate controls passed.")
