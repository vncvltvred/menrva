#!/usr/bin/env python3
"""Exercise the actual AppDir root-resource operations and mock-extracted verifier."""
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile

here = Path(__file__).resolve().parent
recipe = (here / "package.sh").read_text()
start = recipe.index('  install -Dm755 "$HERE/AppRun"')
end = recipe.index('  TOOL=', start)
root_stage = recipe[start:end]
version = '1.2.3'
launcher = '#!/bin/sh\n[ "$#" = 2 ] && [ "$1" = --verify-release ] && [ "$2" = 1.2.3 ] && exit 0\nexit 78\n'

def modes(path):
    return stat.S_IMODE(path.stat().st_mode)

with tempfile.TemporaryDirectory() as temporary:
    base = Path(temporary)
    source = base / 'source'
    source.mkdir()
    helper = source / 'packaging/linux'
    helper.mkdir(parents=True)
    for name in ('AppRun', 'procraft.desktop'):
        (helper / name).write_text(launcher if name == 'AppRun' else '[Desktop Entry]\nName=Fixture\n')
        (helper / name).chmod(0o600)
    icon = source / 'assets/app-icon/hicolor/256x256/apps/menrva.png'
    icon.parent.mkdir(parents=True)
    icon.write_bytes(b'fixture icon')
    icon.chmod(0o600)
    (helper / 'appimage-update.py').write_text("print('X-Fixture=true')\n")
    bins = base / 'bin'; bins.mkdir()
    validator = bins / 'desktop-file-validate'
    validator.write_text('#!/bin/sh\ntest -f "$1"\n'); validator.chmod(0o755)
    env = dict(os.environ, ROOT=str(source), HERE=str(helper), VERSION=version,
               ARCH='x86_64', PATH=str(bins)+os.pathsep+os.defpath)
    for umask in (0o022, 0o027, 0o077):
        appdir = base / f'AppDir-{umask:o}'
        appdir.mkdir()
        subprocess.run(['bash','-euc',root_stage], env=dict(env,APPDIR=str(appdir)), umask=umask, check=True)
        assert modes(appdir/'AppRun') == 0o755
        assert modes(appdir/'procraft.desktop') == modes(appdir/'menrva.png') == 0o644
        assert (appdir/'.DirIcon').is_symlink() and os.readlink(appdir/'.DirIcon') == 'menrva.png'
        for name in ('usr/bin/menrva','usr/bin/procraft'):
            p=appdir/name; p.parent.mkdir(parents=True,exist_ok=True)
            p.write_text(launcher);p.chmod(0o755)
        adapter=appdir/'usr/lib/procraft/libprocraft_web_view.so'
        adapter.parent.mkdir(parents=True)
        adapter.write_bytes(b'fixture adapter');adapter.chmod(0o644)
        receipt=base/f'receipt-{umask:o}'
        with receipt.open('wb') as f:
            subprocess.run(['sha256sum','AppRun','usr/bin/menrva','usr/bin/procraft','procraft.desktop','menrva.png','usr/lib/procraft/libprocraft_web_view.so'],cwd=appdir,stdout=f,check=True)
        # A tiny executable stands in for the AppImage extraction command;
        # no AppImage tool, app binary or package installation is involved.
        extractor=base/'image'
        extractor.write_text('#!/bin/sh\n[ "$1" = --appimage-extract ] || exit 2\ncp -a -- "$FIXTURE_APPDIR" squashfs-root\n')
        extractor.chmod(0o755)
        for mutation in ('exact','private-icon','changed-desktop','symlink-icon','wrong-diricon','absent-diricon','absent-adapter','empty-adapter','changed-adapter','symlink-adapter','linked-adapter-parent'):
            trial=base/f'trial-{umask:o}-{mutation}'
            shutil.copytree(appdir,trial,symlinks=True)
            if mutation=='private-icon': (trial/'menrva.png').chmod(0o600)
            elif mutation=='changed-desktop': (trial/'procraft.desktop').write_text('different')
            elif mutation=='symlink-icon':
                (trial/'menrva.png').unlink();(trial/'menrva.png').symlink_to(icon)
            elif mutation=='wrong-diricon':
                (trial/'.DirIcon').unlink();(trial/'.DirIcon').symlink_to('procraft.desktop')
            elif mutation=='absent-diricon': (trial/'.DirIcon').unlink()
            elif mutation=='absent-adapter': (trial/'usr/lib/procraft/libprocraft_web_view.so').unlink()
            elif mutation=='empty-adapter': (trial/'usr/lib/procraft/libprocraft_web_view.so').write_bytes(b'')
            elif mutation=='changed-adapter': (trial/'usr/lib/procraft/libprocraft_web_view.so').write_bytes(b'changed')
            elif mutation=='symlink-adapter':
                leaf=trial/'usr/lib/procraft/libprocraft_web_view.so'
                leaf.unlink();leaf.symlink_to(adapter)
            elif mutation=='linked-adapter-parent':
                parent=trial/'usr/lib/procraft'
                shutil.rmtree(parent);parent.symlink_to(adapter.parent,target_is_directory=True)
            result=subprocess.run(['bash',str(here/'verify-appimage-payload.sh'),str(extractor),str(receipt),version,str(base)],env=dict(env,FIXTURE_APPDIR=str(trial)),capture_output=True,text=True)
            assert (result.returncode==0)==(mutation=='exact'),(umask,mutation,result.stdout,result.stderr)
    print('Three actual AppDir umask cases and thirty-three mock-extraction verifier cases passed.')
