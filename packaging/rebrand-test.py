#!/usr/bin/env python3
"""Menrva distributable naming and backward-compatible package identities.
No platform build, network, credentials, or installed-system changes.
"""
from pathlib import Path
import json
import os
import plistlib
import re
import runpy
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET

ROOT=Path(__file__).resolve().parent.parent
P=ROOT/'packaging'
CANONICAL_REPO='vncvltvred/menrva'
REPO_URL=f'https://github.com/{CANONICAL_REPO}'

def read(relative): return (ROOT/relative).read_text()

def main():
    inventory=runpy.run_path(str(P/'release-inventory.py'))
    appimage=runpy.run_path(str(P/'linux/appimage-update.py'))
    apk=runpy.run_path(str(P/'android-release-verify.py'))
    version,mini='1.2.3','0.2.4-beta'
    producers=inventory['REQUIRED']|{inventory['ALWAYS_OPTIONAL']}|set(inventory['GATED'].values())
    expected=inventory['inventory'](version,mini,producers,{'x86_64','aarch64'})
    all_assets=set().union(*expected.values())
    assert len(all_assets)==21 and all(name.startswith('menrva-') for name in all_assets)
    assert expected['release-apk']=={f'menrva-{edition}-android-{name}.apk' for edition in (version,'mini-'+mini) for _,name,_ in apk['ABIS']}
    assert apk['FULL_ID']=='hex.vncvltvred.menrva'
    assert apk['MINI_ID']=='hex.vncvltvred.menrva.mini'
    for arch in ('x86_64','aarch64'):
        name=appimage['artifact'](version,arch)
        assert {name,name+'.zsync'}<=expected['release-desktop-linux-'+arch]
    wf=read('.github/workflows/release.yml')
    for old in ('dist/procraft-', '$DIST/procraft-', '/dist/procraft-', 'file="procraft-'):
        assert old not in wf,old
    for label in ('menrva-$VERSION-android-', 'menrva-mini-$mini-android-', 'menrva-$VERSION-ipados-unsigned.ipa','menrva-$VERSION-macos-universal.dmg'):
        assert label in wf,label
    assert 'secrets.PROCRAFT_KEYSTORE_BASE64' in wf and 'secrets.IOS_PROVISIONING_PROFILE' in wf
    assert 'secrets.APPLE_CERTIFICATE_P12' in wf and 'PROCRAFT_APP_VERSION:' in wf
    assert 'secrets.IOS_MINI_PROVISIONING_PROFILE' in wf and 'secrets.IOS_PROVISIONING_PROFILE' in wf
    assert 'assembleMiniRelease' in wf and 'app-mini-release.apk' in wf
    assert 'menrva-$VERSION-ipados' in read('ios/release-edition.sh')
    assert 'menrva-mini-$VERSION-iphoneos' in read('ios/release-edition.sh')
    assert '$ASSET-unsigned.ipa' in read('ios/build-ipa.sh') and '$ASSET-unsigned.ipa' in read('ios/sign-ipa.sh')
    assert '$ASSET.ipa' in read('ios/sign-ipa.sh')
    assert 'Menrva.xcodeproj' in read('ios/build-ipa.sh') and '$PRODUCT.app' in read('ios/build-ipa.sh')
    assert expected['release-iphone-mini']=={f'menrva-mini-{mini}-iphoneos-unsigned.ipa'}
    assert 'menrva-$VERSION-linux-$ARCH' in read('packaging/linux/package.sh')
    assert 'menrva-$VERSION-macos-universal.dmg' in read('packaging/macos/package.sh')
    assert 'menrva-$Version-windows-$Arch.msi' in read('packaging/windows/package.ps1')
    assert 'menrva-$Version-windows-$Arch-portable' in read('packaging/windows/package.ps1')
    desktop=dict(line.split('=',1) for line in read('packaging/linux/procraft.desktop').splitlines() if '=' in line)
    assert desktop['Name']=='Menrva' and desktop['Exec']=='menrva %F' and desktop['MimeType']=='application/x-procraft;'
    assert desktop['Icon']=='menrva' and desktop['StartupWMClass']=='ProCraft'
    mime=ET.parse(P/'linux/procraft.xml').getroot(); ns={'m':'http://www.freedesktop.org/standards/shared-mime-info'}
    typ=mime.find('m:mime-type',ns)
    assert typ.get('type')=='application/x-procraft' and typ.find('m:glob',ns).get('pattern')=='*.procraft'
    assert typ.find('m:comment',ns).text=='Menrva Artwork'
    # Installed/distribution metadata follows the canonical fork, while
    # package and document compatibility identifiers remain independent.
    assert re.findall(r"^url='([^']+)'$", read('packaging/linux/arch/PKGBUILD.in'), re.M)==[REPO_URL]
    assert re.findall(r'^URL:\s*(\S+)$', read('packaging/linux/rpm/menrva.spec'), re.M)==[REPO_URL]
    metainfo=ET.parse(P/'linux/menrva.metainfo.xml').getroot()
    urls=[(u.get('type'),u.text) for u in metainfo.findall('url')]
    assert urls==[('homepage',REPO_URL),('bugtracker',REPO_URL+'/issues')]
    assert metainfo.findtext('id')=='hex.vncvltvred.menrva'
    assert metainfo.findtext('launchable')=='hex.vncvltvred.menrva.desktop'
    assert metainfo.findtext('provides/binary')=='menrva'
    assert metainfo.findtext('provides/mediatype')=='application/x-procraft'
    assert '\nname: procraft\n' in read('packaging/linux/nfpm.yaml')
    plist=plistlib.loads((P/'macos/Info.plist').read_bytes())
    assert plist['CFBundleDisplayName']==plist['CFBundleName']=='Menrva'
    assert plist['CFBundleIdentifier']=='hex.vncvltvred.menrva' and plist['CFBundleExecutable']=='menrva'
    uti=plist['UTExportedTypeDeclarations'][0]
    assert uti['UTTypeIdentifier']=='hex.vncvltvred.menrva.artwork'
    assert uti['UTTypeTagSpecification']['public.filename-extension']==['procraft']
    assert plist['UTImportedTypeDeclarations'][0]['UTTypeIdentifier']=='io.github.artcraftandroid.procraft.artwork'
    assert 'io.github.artcraftandroid.procraft.artwork' in plist['CFBundleDocumentTypes'][0]['LSItemContentTypes']
    wix=ET.parse(P/'windows/procraft.wxs').getroot(); w={'w':'http://wixtoolset.org/schemas/v4/wxs'}
    package=wix.find('w:Package',w); assert package.get('Name')=='Menrva'
    assert package.get('UpgradeCode')=='EC507040-DA02-41B4-AB27-7FE1AA22F2E5'
    assert package.find('.//w:RegistrySearch',w).get('Key')=='Software\\ProCraft'
    shortcut=wix.find('.//w:Shortcut',w); assert shortcut.get('Name')=='Menrva'
    app=wix.find('.//w:Component[@Id="App"]',w); primary=wix.find('.//w:Component[@Id="MenrvaExecutable"]',w)
    assert app.get('Guid')=='ACC6EA13-1460-4C60-8E6A-0479BAD6FEB4'
    old_file=app.find('w:File',w); new_file=primary.find('w:File',w)
    assert old_file.get('Id')=='ProCraftExe' and old_file.get('Name')=='ProCraft.exe'
    assert new_file.get('Id')=='MenrvaExe' and new_file.get('Name')=='Menrva.exe'
    assert old_file.get('KeyPath')==new_file.get('KeyPath')=='yes'
    assert old_file.get('Source')==new_file.get('Source')=='$(var.BinDir)\\Menrva.exe'
    assert primary.get('Guid')!=app.get('Guid')
    assert package.find('w:Property[@Id="WixShellExecTarget"]',w).get('Value')=='[#MenrvaExe]'
    assert 'name = "menrva"\npath = "src/main.rs"' in read('desktop/Cargo.toml')
    assert 'dst: /usr/bin/menrva' in read('packaging/linux/nfpm.yaml') and 'dst: /usr/bin/procraft' in read('packaging/linux/nfpm.yaml')
    assert 'mainProgram = assetStem;' in read('packaging/nix/package.nix')
    registry=wix.findall('.//w:RegistryValue',w)
    assert any(v.get('Key')=='Software\\Classes\\.procraft\\OpenWithProgids' and v.get('Name')=='ProCraft.Artwork.1' for v in registry)
    # Historical Nix pins are content-addressed and keep their actual upstream name/hash.
    pinned=json.loads((P/'nix/release.json').read_text())
    assert pinned['assetStem'] in ('procraft','menrva') and re.fullmatch(r'[0-9A-Za-z][0-9A-Za-z.-]{0,127}',pinned['version'])
    assert set(pinned['sha256'])=={'x86_64','aarch64'} and all(re.fullmatch(r'[0-9a-f]{64}',v) for v in pinned['sha256'].values())
    if pinned['version']=='0.0.9-beta':
        assert pinned['assetStem']=='procraft'
        assert pinned['sha256']=={'x86_64':'e304653b2ebdf47ada40568246250148bdc9a4045069955bc0f1e3b13c21b720','aarch64':'1ec46158da8773a276f40e8c1a5ede9e7d90dd5a028cf8f1f1db54a54b25e116'}
    assert 'https://github.com/${repository}/releases/download/' in read('packaging/nix/package.nix')
    assert re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_.-]{0,99}/[A-Za-z0-9][A-Za-z0-9_.-]{0,99}',pinned['repository'])
    if pinned['version']=='0.0.9-beta': assert pinned['repository']=='bearcraft-studios/procraft'
    assert '${assetStem}-${version}-linux-${arch}.tar.gz' in read('packaging/nix/package.nix')
    # Exercise the actual updater shell against synthetic historical/new release
    # receipts, never contact GitHub or change the tracked release.json.
    with tempfile.TemporaryDirectory(prefix='menrva-rebrand-') as tmp:
        t=Path(tmp); script=t/'update.sh'; receipt=t/'release.json'; sums=t/'sums'; mock=t/'curl'
        shutil.copyfile(P/'nix/update.sh',script)
        fetch_marker=t/'curl-called'
        mock.write_text('#!/bin/sh\nprintf "%s\\n" "$@" >"$CURL_MARKER"\n[ "$1" = -fsSL ] && [ "$2" = https://github.com/$EXPECTED_REPO/releases/download/v1.2.3/SHA256SUMS.txt ] || exit 8\ncat "$CHECKSUM_FIXTURE"\n');mock.chmod(0o755)
        env={'PATH':str(t)+os.pathsep+os.defpath,'CHECKSUM_FIXTURE':str(sums),'EXPECTED_REPO':CANONICAL_REPO,'CURL_MARKER':str(fetch_marker)}
        def line(stem,arch,digit):return f'{digit*64}  {stem}-1.2.3-linux-{arch}.tar.gz\n'
        old=line('procraft','x86_64','a')+line('procraft','aarch64','b')
        new=line('menrva','x86_64','c')+line('menrva','aarch64','d')
        def check(contents, wanted):
            sums.write_text(contents); receipt.write_bytes(b'unchanged receipt')
            result=subprocess.run(['bash',str(script),'v1.2.3'],env=env,capture_output=True,text=True)
            if wanted is None:
                assert result.returncode!=0 and receipt.read_bytes()==b'unchanged receipt',(contents,result.stdout,result.stderr)
            else:
                assert result.returncode==0,result.stderr
                actual=json.loads(receipt.read_text());assert actual['assetStem']==wanted and actual['version']==version and actual['repository']==CANONICAL_REPO
                digits=('a','b') if wanted=='procraft' else ('c','d')
                assert actual['sha256']==dict(zip(('x86_64','aarch64'),(d*64 for d in digits)))
        check(old,'procraft');check(new,'menrva');check(old+new,'menrva')
        check(old+line('menrva','x86_64','c'),None);check(new+line('menrva','x86_64','c'),None)
        check(line('menrva','x86_64','c')+line('procraft','aarch64','b'),None)
        check(old.replace('a'*64,'z'*64),None)
        sums.write_text(old); receipt.write_bytes(b'unchanged receipt')
        upstream_env=dict(env, EXPECTED_REPO='bearcraft-studios/procraft')
        result=subprocess.run(['bash',str(script),'v1.2.3','bearcraft-studios/procraft'],env=upstream_env,capture_output=True,text=True)
        assert result.returncode==0,result.stderr
        assert json.loads(receipt.read_text())['repository']=='bearcraft-studios/procraft'
        # A deliberate historical feed override still chooses its exact
        # repository; a positional canonical repository takes precedence.
        override=dict(upstream_env,MENRVA_RELEASE_REPOSITORY='bearcraft-studios/procraft')
        receipt.write_bytes(b'unchanged receipt')
        result=subprocess.run(['bash',str(script),'v1.2.3'],env=override,capture_output=True,text=True)
        assert result.returncode==0,result.stderr
        assert json.loads(receipt.read_text())['repository']=='bearcraft-studios/procraft'
        receipt.write_bytes(b'unchanged receipt')
        result=subprocess.run(['bash',str(script),'v1.2.3',CANONICAL_REPO],
                              env=dict(override,EXPECTED_REPO=CANONICAL_REPO),capture_output=True,text=True)
        assert result.returncode==0,result.stderr
        assert json.loads(receipt.read_text())['repository']==CANONICAL_REPO
        # Positional precedence also holds when the *unused* env override is empty.
        empty_env=dict(env,MENRVA_RELEASE_REPOSITORY='')
        receipt.write_bytes(b'unchanged receipt')
        result=subprocess.run(['bash',str(script),'v1.2.3',CANONICAL_REPO],env=empty_env,capture_output=True,text=True)
        assert result.returncode==0,result.stderr
        assert json.loads(receipt.read_text())['repository']==CANONICAL_REPO

        def refuse_without_fetch(args, selected_env):
            fetch_marker.unlink(missing_ok=True)
            receipt.write_bytes(b'unchanged receipt')
            before=receipt.stat()
            result=subprocess.run(['bash',str(script),*args],env=selected_env,capture_output=True,text=True)
            after=receipt.stat()
            assert result.returncode==2 and not fetch_marker.exists(),(args,result.stdout,result.stderr)
            assert receipt.read_bytes()==b'unchanged receipt'
            assert (before.st_ino,before.st_mode,before.st_mtime_ns)==(after.st_ino,after.st_mode,after.st_mtime_ns)
            assert not list(t.glob('.release.json.*'))
        refuse_without_fetch(['v1.2.3','../bad/repo'],env)
        refuse_without_fetch([],env)
        refuse_without_fetch([''],env)
        refuse_without_fetch(['v1.2.3',CANONICAL_REPO,'ignored'],env)
        refuse_without_fetch(['v1.2.3',CANONICAL_REPO,''],env)
        refuse_without_fetch(['v1.2.3',''],env)
        refuse_without_fetch(['v1.2.3',''],override)
        refuse_without_fetch(['v1.2.3'],empty_env)
        refuse_without_fetch(['v1.2.3'],dict(env,MENRVA_RELEASE_REPOSITORY='../bad/repo'))

    print('Menrva packaging identity: 21 assets, preserved format/install/signing owners, 20 isolated Nix checksum/repository/argument cases passed.')

if __name__=='__main__':main()
