#!/usr/bin/env python3
"""Inspect the real app or its packaged IPA's Info.plist, never execute it."""
from pathlib import Path, PurePosixPath
import plistlib
import re
import sys
import zipfile

EDITIONS={'ipad':('Menrva','hex.vncvltvred.menrva',2),
          'mini':('MenrvaMini','hex.vncvltvred.menrva.mini',1)}
WIDGET_ID='hex.vncvltvred.menrva.RecentWidget'
APP_GROUP='group.hex.vncvltvred.menrva'


def require(ok,message):
    if not ok: raise ValueError(message)

def verify_info(data, edition, version, build):
    require(len(data)<=1024*1024,'oversized Info.plist')
    info=plistlib.loads(data)
    product,bundle,family=EDITIONS[edition]
    expected=(bundle,product,[family],version.split('-',1)[0],build,version if '-' in version else '')
    actual=(info.get('CFBundleIdentifier'),info.get('CFBundleExecutable'),info.get('UIDeviceFamily'),
            info.get('CFBundleShortVersionString'),info.get('CFBundleVersion'),info.get('ProCraftNightly',''))
    require(actual==expected,f'{edition} bundle/family/version identity mismatch: {actual!r}, expected {expected!r}')

def verify(kind,path,edition,version,build):
    require(edition in EDITIONS and re.fullmatch(r'[0-9A-Za-z][0-9A-Za-z.-]{0,127}',version) and re.fullmatch(r'[0-9]{1,9}',build),'unsafe edition/version/build')
    product,_,_=EDITIONS[edition]; directory=product+'.app'
    if kind=='app':
        require(path.is_dir() and path.name==directory and not path.is_symlink(),'wrong archived app directory')
        info=path/'Info.plist'; exe=path/product
        require(info.is_file() and not info.is_symlink() and info.stat().st_size<=1024*1024,'missing/oversized app Info.plist')
        require(exe.is_file() and not exe.is_symlink() and exe.stat().st_size>0,'missing/empty app executable')
        if edition=='mini':require(not list(path.glob('PlugIns/*.appex')),'Mini must not embed the iPad widget or another extension')
        verify_info(info.read_bytes(),edition,version,build)
    elif kind=='ipa':
        require(path.is_file() and not path.is_symlink() and path.stat().st_size>0,'missing/empty IPA')
        with zipfile.ZipFile(path) as z:
            names=z.namelist(); prefix='Payload/'+directory+'/'
            require(len(names)==len(set(names)),'duplicate IPA entries')
            for name in names:
                # A produced IPA owns one exact Payload app. Refuse foreign
                # roots and path traversal before any signing extraction.
                parts=PurePosixPath(name).parts
                require(name=='Payload/' or (name.startswith(prefix) and '\\' not in name and not name.startswith('/') and '..' not in parts), 'foreign or unsafe IPA member')
                if edition=='mini':require(not any(p.endswith('.appex') for p in parts),'Mini IPA contains extension')
            info=z.getinfo(prefix+'Info.plist'); exe=z.getinfo(prefix+product)
            require(info.file_size<=1024*1024 and exe.file_size>0 and not exe.is_dir(),'missing/empty IPA owner')
            verify_info(z.read(info),edition,version,build)
    else: raise ValueError('expected app|ipa')
    print(f'{edition}: {product}, {EDITIONS[edition][1]}, family {EDITIONS[edition][2]}, version {version} build {build} verified')

def verify_profile(path, edition, group_required, team):
    # The OS security tool supplies this decoded profile. The certificate,
    # provisioning signature and app codesign checks themselves remain native.
    require(edition in ('ipad','mini','widget') and group_required in ('group','no-group'),'unknown profile owner')
    require(path.is_file() and path.stat().st_size<=4*1024*1024,'missing/oversized profile')
    profile=plistlib.loads(path.read_bytes()); teams=profile.get('TeamIdentifier',[])
    require(isinstance(teams,list) and teams and teams[0]==team and isinstance(team,str) and team,'profile TeamIdentifier mismatch')
    entitlements=profile.get('Entitlements',{}); app_id=entitlements.get('application-identifier','')
    bundle=WIDGET_ID if edition=='widget' else EDITIONS[edition][1]; wanted=team+'.'+bundle
    # Only an iPad without widget signing may use its previous wildcard path.
    exact=app_id==wanted
    wildcard=(edition=='ipad' and group_required=='no-group' and isinstance(app_id,str)
              and app_id.startswith(team+'.') and app_id.endswith('.*') and app_id.count('*')==1
              and wanted.startswith(app_id[:-1]))
    require(exact or wildcard,f'{edition} requires its migrated provisioning App ID')
    groups=entitlements.get('com.apple.security.application-groups',[])
    require(isinstance(groups,list) and all(isinstance(g,str) for g in groups),'invalid profile app groups')
    require(not groups or exact,'wildcard profile cannot grant a migrated app group')
    if edition=='mini':require(not groups and group_required=='no-group','Mini profile must not contain an app group')
    elif edition=='widget' or group_required=='group':require(groups==[APP_GROUP],'iPad/widget profile requires exactly the migrated app group')
    else:require(groups in ([],[APP_GROUP]),'iPad profile has foreign/legacy app group')
    print(f'{edition}: migrated profile App ID/team/group admitted')

if __name__=='__main__':
    try:
        kind,path,edition,version,build=sys.argv[1:]
        if kind=='profile':verify_profile(Path(path),edition,version,build)
        else:verify(kind,Path(path),edition,version,build)
    except (ValueError,OSError,KeyError,plistlib.InvalidFileException,zipfile.BadZipFile) as e:
        raise SystemExit(f'IPA identity refusal: {e}')
