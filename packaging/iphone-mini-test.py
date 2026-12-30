#!/usr/bin/env python3
"""Actual iOS packaging scripts against isolated synthetic Xcode outputs.
No Cargo, SDK, Apple credentials, signing service or downloads.
"""
from pathlib import Path
import os
import plistlib
import shutil
import struct
import subprocess
import tempfile
import zipfile

ROOT=Path(__file__).resolve().parent.parent
VERSION='1.2.3'; BUILD='1020399'; MINI='0.0.1-alpha'; PB='101'


def macho_fixture(cpu=0x0100000c, subtype=0, filetype=2, platform=2, commands=None,
                  count=None, command_bytes=None):
    # Non-executable structural fixtures, using Apple's documented on-disk
    # Mach-O layout; no real SDK or native app binary is produced.
    uuid = struct.pack('<2I16s', 0x1b, 24, b'synthetic UUID!!')
    build = struct.pack('<8I', 0x32, 32, platform, 0x00110000, 0x00120000, 1, 3, 0x00010000)
    commands = (uuid, build) if commands is None else commands
    raw = b''.join(commands)
    header = struct.pack('<8I', 0xfeedfacf, cpu, subtype, filetype,
                         len(commands) if count is None else count,
                         len(raw) if command_bytes is None else command_bytes, 0, 0)
    return header + raw + b'fixture payload, not native code'


def macho_fixtures():
    build = struct.pack('<6I', 0x32, 24, 2, 0x00110000, 0x00120000, 0)
    legacy = struct.pack('<4I', 0x25, 16, 0x00110000, 0x00120000)
    signature = struct.pack('<4I', 0x1d, 16, 72, 0)
    positives = {
        'device': macho_fixture(),
        'arm64-v8': macho_fixture(subtype=1),
        'signature-command': macho_fixture(commands=(build, signature)),
    }
    negatives = {
        'text': b'synthetic executable; not even Mach-O',
        'truncated-header': macho_fixture()[:31],
        'wrong-cpu': macho_fixture(cpu=0x01000007),
        'arm64e': macho_fixture(subtype=2),
        'wrong-filetype': macho_fixture(filetype=6),
        'simulator': macho_fixture(platform=7),
        'catalyst': macho_fixture(platform=6),
        'macos': macho_fixture(platform=1),
        'legacy-only': macho_fixture(commands=(legacy,)),
        'legacy-and-modern': macho_fixture(commands=(legacy, build)),
        'ambiguous-platform': macho_fixture(commands=(build, build)),
        'missing-platform': macho_fixture(commands=(signature,)),
        'oversized-load-commands': macho_fixture(command_bytes=1024*1024+8),
        'truncated-load-commands': macho_fixture(command_bytes=4096),
        'zero-command-count': macho_fixture(count=0),
        'mismatched-command-count': macho_fixture(count=1),
        'too-many-commands': macho_fixture(count=200),
        'unaligned-command': macho_fixture(commands=(struct.pack('<2I', 0x1b, 9), build)),
        'out-of-range-command': macho_fixture(commands=(struct.pack('<2I', 0x1b, 256), build)),
        'truncated-build-command': macho_fixture(commands=(struct.pack('<4I', 0x32, 16, 2, 0),)),
        'wrong-tool-count': macho_fixture(commands=(struct.pack('<6I', 0x32, 24, 2, 0, 0, 1),)),
    }
    return positives, negatives


def main():
    with tempfile.TemporaryDirectory(prefix='menrva-mini-') as d:
        t=Path(d); repo=t/'repo'; mock=t/'mock'; mock.mkdir()
        for f in ('packaging/release-name.sh','packaging/mini-release-name.sh','ios/release-edition.sh','ios/package-identity.py','ios/build-ipa.sh','ios/sign-ipa.sh','android/gradle.properties','mini/android/version.properties'):
            p=repo/f;p.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(ROOT/f,p)
        # Fixture tests compute their own expected tracked Mini base from
        # validated stable properties so a legitimate later version works.
        props=(repo/'mini/android/version.properties').read_text()
        vals=dict(line.split('=',1) for line in props.splitlines() if line.startswith('mini.'))
        mini,pbuild=vals['mini.version'],vals['mini.versionCode']
        (repo/'ios/build-rust.sh').write_text('#!/bin/bash\nset -eu\nprintf "core:%s:%s:%s\\n" "$PROCRAFT_APP_VERSION" "$1" "${PROCRAFT_WIDGET:-}" >>"$TRACE"\nmkdir -p "$PWD/Generated"\n')
        def create(name,text):p=mock/name;p.write_text(text);p.chmod(0o755)
        create('xcodegen','#!/bin/sh\nprintf "gen:%s\\n" "${PROCRAFT_WIDGET:-}" >>"$TRACE"\n')
        create('ditto','#!/bin/sh\nset -eu\ncp -R "$1" "$2"\n'
               'if [ "${MOCK_FAIL:-}" = copied-simulator ]; then\n'
               '  product=$(basename "$1" .app)\n'
               '  cp "$MOCK_BINARY_DIR/simulator" "$2/$product"\n'
               'fi\n')
        binaries=t/'binaries';binaries.mkdir()
        positives,negatives=macho_fixtures()
        for label,data in {**positives,**negatives}.items():(binaries/label).write_bytes(data)
        create('uuidgen','#!/bin/sh\nprintf fixture-uuid\\n\n')
        create('security','#!/bin/sh\nprintf "security:%s\\n" "$1" >>"$TRACE"\nexit 71\n')
        create('xcodebuild',r'''#!/usr/bin/env python3
import os,sys,plistlib
from pathlib import Path
a=sys.argv[1:]; product=a[a.index('-scheme')+1]; archive=Path(a[a.index('-archivePath')+1]); opts=dict(x.split('=',1) for x in a if '=' in x)
assert a[a.index('-project')+1].endswith('/Menrva.xcodeproj')
assert opts['CODE_SIGNING_ALLOWED']=='NO' and opts['ARCHS']=='arm64'
mode=os.environ.get('MOCK_FAIL',''); mini=product=='MenrvaMini'
if mode=='xcode':raise SystemExit(72)
app=archive/'Products/Applications'/f'{product}.app';app.mkdir(parents=True,exist_ok=True)
info={'CFBundleIdentifier':'hex.vncvltvred.menrva'+('.mini' if mini else ''),'CFBundleExecutable':product,'UIDeviceFamily':[1 if mini else 2], 'CFBundleShortVersionString':opts['MARKETING_VERSION'],'CFBundleVersion':opts['CURRENT_PROJECT_VERSION'],'ProCraftNightly':opts['PROCRAFT_NIGHTLY']}
if mode=='wrong-bundle':info['CFBundleIdentifier']='hex.vncvltvred.menrva'
if mode=='wrong-family':info['UIDeviceFamily']=[2]
if mode=='wrong-version':info['CFBundleVersion']='987654'
if mode=='profile':(app/'embedded.mobileprovision').write_bytes(b'fixture')
if mode=='widget-profile':
    widget=app/'PlugIns/RecentWidget.appex'; widget.mkdir(parents=True)
    (widget/'embedded.mobileprovision').write_bytes(b'fixture')
if mode=='signature-resources':
    (app/'_CodeSignature').mkdir()
    (app/'_CodeSignature/CodeResources').write_bytes(b'fixture')
if mode=='widget':(app/'PlugIns/RecentWidget.appex').mkdir(parents=True)
(app/'Info.plist').write_bytes(plistlib.dumps(info,fmt=plistlib.FMT_BINARY))
binaries=Path(os.environ['MOCK_BINARY_DIR']); fixture=binaries/mode
(app/product).write_bytes((fixture if fixture.is_file() else binaries/'device').read_bytes())
with open(os.environ['TRACE'],'a') as trace:trace.write(f'archive:{product}:{opts["MARKETING_VERSION"]}:{opts["CURRENT_PROJECT_VERSION"]}:{os.environ.get("PROCRAFT_WIDGET","")}\n')
''')
        # Mock zip fail only when requested; otherwise delegate to the real ZIP tool.
        real_zip=shutil.which('zip');assert real_zip
        create('zip',f'#!/bin/sh\n[ "${{MOCK_FAIL:-}}" != zip ] || exit 73\nexec "{real_zip}" "$@"\n')
        dist=t/'dist'; signed=t/'signed'; trace=t/'trace';trace.touch()
        base={'PATH':str(mock)+os.pathsep+os.defpath,'HOME':str(t),'TRACE':str(trace),'VERSION':VERSION,'BUILD':BUILD,'DIST':str(dist),'SIGNED_DIST':str(signed),'CARGO_TARGET_DIR':str(t/'target'),'PROCRAFT_WIDGET':'YES','MOCK_BINARY_DIR':str(binaries)}
        def run(script,*args,ok=True,reason=None,**extra):
            r=subprocess.run(['bash',str(repo/script),*args],cwd=repo,env=dict(base,**extra),text=True,capture_output=True)
            assert (r.returncode==0)==ok,(script,args,extra,r.stdout,r.stderr)
            if reason: assert reason in r.stderr,r.stderr
            return r.stdout
        def verify(path,edition,version,build,ok=True,kind='ipa'):
            r=subprocess.run(['python3',str(repo/'ios/package-identity.py'),kind,str(path),edition,version,build],capture_output=True,text=True)
            assert (r.returncode==0)==ok,(r.stdout,r.stderr)
            return r

        def replace_executable(source, output, product, data):
            # Preserve the actual Info.plist and every other entry of the
            # producer's valid fixture IPA; substitute only executable bytes.
            executable=f'Payload/{product}.app/{product}'
            with zipfile.ZipFile(source) as old,zipfile.ZipFile(output,'w') as new:
                for item in old.infolist():
                    new.writestr(item,data if item.filename==executable else old.read(item))
        assert run('packaging/mini-release-name.sh',VERSION)==f'mini_version={mini}\nmini_build={pbuild}\n'
        nightly=VERSION+'-nightly.20261225.1'; pn=mini+'-nightly.20261225.1'
        assert run('packaging/mini-release-name.sh',nightly)==f'mini_version={pn}\nmini_build={pbuild}\n'
        run('packaging/mini-release-name.sh','../bad',ok=False)
        # Separate scheme, version, product, output and family, shared core.
        run('ios/build-ipa.sh'); ipad=dist/f'menrva-{VERSION}-ipados-unsigned.ipa'; ipad_bytes=ipad.read_bytes();verify(ipad,'ipad',VERSION,BUILD)
        run('ios/build-ipa.sh','--edition','mini',MINI_VERSION=mini,MINI_BUILD=pbuild)
        phone=dist/f'menrva-mini-{mini}-iphoneos-unsigned.ipa'; phone_bytes=phone.read_bytes();verify(phone,'mini',mini,pbuild)
        assert ipad.read_bytes()==ipad_bytes
        traces=trace.read_text().splitlines()
        assert f'core:{VERSION}:iphoneos:YES' in traces and f'core:{VERSION}:iphoneos:NO' in traces
        assert f'archive:Menrva:{VERSION}:{BUILD}:YES' in traces and f'archive:MenrvaMini:{mini.split("-")[0]}:{pbuild}:NO' in traces
        run('ios/build-ipa.sh','--edition','mini',VERSION=nightly,MINI_VERSION=pn,MINI_BUILD=pbuild)
        verify(dist/f'menrva-mini-{pn}-iphoneos-unsigned.ipa','mini',pn,pbuild)
        # Exact device architecture/platform must survive both the archived
        # app gate and the actual packaged ZIP gate. All failed rebuilds leave
        # the previous valid IPA bytes intact.
        for fail in ('wrong-bundle','wrong-family','wrong-version','widget','xcode','zip',
                     'wrong-cpu','simulator','copied-simulator'):
            run('ios/build-ipa.sh','--edition','mini',ok=False,MOCK_FAIL=fail)
            assert phone.read_bytes()==phone_bytes and ipad.read_bytes()==ipad_bytes,fail
        # Even a correctly named, otherwise valid IPA must not carry tester
        # provisioning or signature resources into the unsigned distribution.
        for edition,fail in [('ipad','widget-profile'), ('ipad','profile'), ('mini','profile'),
                             ('ipad','signature-resources'), ('mini','signature-resources')]:
            run('ios/build-ipa.sh','--edition',edition,ok=False,MOCK_FAIL=fail,
                reason='signing material in unsigned IPA')
            assert phone.read_bytes()==phone_bytes and ipad.read_bytes()==ipad_bytes,fail
        # A destination directory/symlink is not an overwrite target. Atomic
        # publication does not traverse either, and leaves its referent intact.
        phone.unlink();phone.mkdir();(phone/'unowned').write_bytes(b'unchanged')
        run('ios/build-ipa.sh','--edition','mini',ok=False)
        assert (phone/'unowned').read_bytes()==b'unchanged' and list(phone.iterdir())==[phone/'unowned']
        shutil.rmtree(phone);phone.symlink_to(ipad)
        run('ios/build-ipa.sh','--edition','mini',ok=False)
        assert phone.is_symlink() and ipad.read_bytes()==ipad_bytes
        phone.unlink();phone.write_bytes(phone_bytes)
        run('ios/build-ipa.sh','--edition','mini',ok=False,MINI_VERSION='9.9.9')
        run('ios/build-ipa.sh','--edition','unknown',ok=False)
        # A valid opposite edition's IPA, or extra archive contents, cannot
        # pass the other edition's pre-signing identity check.
        verify(ipad,'mini',mini,pbuild,ok=False);verify(phone,'ipad',VERSION,BUILD,ok=False)
        foreign=t/'foreign.ipa';shutil.copyfile(phone,foreign)
        with zipfile.ZipFile(foreign,'a') as z:z.writestr('Payload/Foreign.app/Info.plist',b'foreign')
        verify(foreign,'mini',mini,pbuild,ok=False)
        # Ordinary identity checks still work on tester packages.
        tester=t/'tester.ipa';shutil.copyfile(phone,tester)
        with zipfile.ZipFile(tester,'a') as z:
            z.writestr('Payload/MenrvaMini.app/embedded.mobileprovision',b'fixture')
        verify(tester,'mini',mini,pbuild)
        # Independently exercise both physical source forms and both
        # edition identities with precisely the same otherwise valid plist.
        # A signature load command alone is allowed: the signed tester
        # route has its own native codesign verification.
        device_cases=0
        for edition,product,source,version,build in (
            ('ipad','Menrva',ipad,VERSION,BUILD),
            ('mini','MenrvaMini',phone,mini,pbuild),
        ):
            app=t/(product+'.app');app.mkdir()
            with zipfile.ZipFile(source) as z:
                (app/'Info.plist').write_bytes(z.read(f'Payload/{product}.app/Info.plist'))
            for ok,fixtures in ((True,positives),(False,negatives)):
                for label,data in fixtures.items():
                    (app/product).write_bytes(data)
                    replaced=t/f'{edition}-{label}.ipa'
                    replace_executable(source,replaced,product,data)
                    r=verify(app,edition,version,build,ok=ok,kind='app')
                    z=verify(replaced,edition,version,build,ok=ok)
                    if not ok:
                        assert 'Mach-O' in r.stderr and 'Mach-O' in z.stderr,(label,r.stderr,z.stderr)
                    device_cases+=2
        # Signing is tester-only. Mini must not consult iPad credentials.
        assert 'no mini signing secrets' in run('ios/sign-ipa.sh','--edition','mini',IOS_CERTIFICATE_P12='fixture',IOS_CERTIFICATE_PASSWORD='fixture',IOS_PROVISIONING_PROFILE='fixture')
        assert 'no ipad signing secrets' in run('ios/sign-ipa.sh')
        assert not any(l.startswith('security:') for l in trace.read_text().splitlines())
        # The actual signer rejects a substituted iPad archive before even
        # reaching the mock keychain. A genuine Mini witness reaches only
        # the independently supplied Mini credential branch (then mock fails).
        creds=dict(IOS_MINI_CERTIFICATE_P12='Zml4dHVyZQ==',IOS_MINI_CERTIFICATE_PASSWORD='fixture',IOS_MINI_PROVISIONING_PROFILE='Zml4dHVyZQ==')
        phone.write_bytes(ipad_bytes)
        run('ios/sign-ipa.sh','--edition','mini',ok=False,**creds)
        assert not any(l.startswith('security:') for l in trace.read_text().splitlines())
        phone.write_bytes(phone_bytes)
        wrong_device=t/'wrong-device-before-sign.ipa'
        replace_executable(phone,wrong_device,'MenrvaMini',negatives['simulator'])
        phone.write_bytes(wrong_device.read_bytes())
        run('ios/sign-ipa.sh','--edition','mini',ok=False,**creds)
        assert not any(l.startswith('security:') for l in trace.read_text().splitlines())
        phone.write_bytes(phone_bytes)
        signed.mkdir(exist_ok=True); previous=signed/f'menrva-mini-{mini}-iphoneos.ipa'; previous.write_bytes(b'prior signed artifact')
        run('ios/sign-ipa.sh','--edition','mini',ok=False,**creds)
        assert 'security:create-keychain' in trace.read_text() and previous.read_bytes()==b'prior signed artifact'
        # The actual profile validator admits only the new explicit Mini ID,
        # no shared group; both widget participants must grant the exact new group.
        team='FIXTEAM123'; full='hex.vncvltvred.menrva'; group='group.hex.vncvltvred.menrva'; profile=t/'profile.plist'
        def profile_case(edition,bundle,groups,required='no-group',ok=True,profile_team=team):
            data={'TeamIdentifier':[profile_team],'Entitlements':{'application-identifier':profile_team+'.'+bundle}}
            if groups is not None:data['Entitlements']['com.apple.security.application-groups']=groups
            profile.write_bytes(plistlib.dumps(data))
            r=subprocess.run(['python3',str(repo/'ios/package-identity.py'),'profile',str(profile),edition,required,team],capture_output=True,text=True)
            assert (r.returncode==0)==ok,(edition,bundle,groups,r.stdout,r.stderr)
        profile_case('mini',full+'.mini',None)
        profile_case('mini','io.github.artcraftandroid.procraft.pocket',None,ok=False)
        profile_case('mini',full+'.*',None,ok=False)
        profile_case('mini',full+'.mini',[group],ok=False)
        profile_case('ipad',full,None)
        profile_case('ipad','hex.vncvltvred.*',None)
        profile_case('ipad','hex.vncvltvred.*',[group],ok=False)
        profile_case('ipad',full,[group],'group')
        profile_case('ipad',full,None,'group',ok=False)
        profile_case('ipad',full,['group.io.github.artcraftandroid.procraft'],ok=False)
        profile_case('widget',full+'.RecentWidget',[group],'group')
        profile_case('widget',full+'.RecentWidget',['group.io.github.artcraftandroid.procraft'],'group',ok=False)
        profile_case('widget',full+'.RecentWidget',[group],'group',ok=False,profile_team='OTHERTEAM')
        # Invalid tracked code refuses without a partial resolver output.
        (repo/'mini/android/version.properties').write_text(props.replace(f'mini.versionCode={pbuild}','mini.versionCode=999'))
        assert run('packaging/mini-release-name.sh',VERSION,ok=False)==''
    print(f'iPhone Mini: actual edition resolver/build/sign routes, {device_cases} direct device executable controls, '
          'eleven package/destination refusals, five unsigned distribution refusals, distinct credentials and previous output custody passed.')

if __name__=='__main__':main()
