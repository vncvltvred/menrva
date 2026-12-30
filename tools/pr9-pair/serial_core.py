"""PR 9 diagnostic template for independent review. An unset pin blocks all execution."""
import argparse, hashlib, io, json, os, re, selectors, shutil, signal, stat, subprocess
import sys, time, types, zipfile
from pathlib import Path
from decimal import Decimal

BASE = "100b7d090a917ecea73a8ee61de86b30f31db98a"
TREE = "5a4d9f46178305a520776fe164c500c608f5cfcf"
LOCK = "01e880099f43eaaf3e5e023bd1b7358d994c5268eeb3b7d9aa1e1a6da77475c9"
# Immutable, independently reviewed parent only. No CLI or environment override.
SOURCE_TREE = "7c73059bdf88cd913acec80da4b38644b8024e8d"
PRODUCT_TREE = "7e4517520ea9f972255d3e3f2ded7ae081a2927d"
SOURCE_COMMIT = "3c2950dd464a3497a5c9c385e964133acc8be215"
INVENTORY_SIZE = 3094
BATCH = b'android/gradlew.bat'
BATCH_OID = 'db3a6ac207e507b0bc1635a9f2c18d3b174e682e'
BATCH_RAW = '94102713eb8fb22d032397924c0f38ab2da783ba60d07054339f1190a0c4e2cd'
BATCH_PHYSICAL = '1d297e00bd21de3ace22b4d7f2de1f9dfa858883d66bbf7c1ccbecccec8f4f3b'
ATTR_OID = '7864e0b0b41cac59e0eaa057580006b2a62a137a'
VALIDATOR = "8e140539da67d1f7b18ab8eedf9dea5950954225b6d61c7ceaac12cbe27a7401"
VALIDATOR_SOURCE = "f517311788b1cea1391db8586fca8233eb3f241f833e4cd2de971e07777997d9"
VALIDATOR_TEST = "ece25fa3a838dde91aa0cba54cd31a268cf1087b7251bc1dde09426b59717167"
VALIDATOR_PATCH = "0177dc3515475fad59703f68d190afec522de83bbfb6efb272181ae9f4f2ed03"
VALIDATOR_PROFILE = "b08a3311d51d6078af29f91647adfbb86a2f6368c677c6689b8b0dc89a930852"
SCHEMA = "menrva-hold-observer-100b7d09-v2"
PATCHES = [
    "e60049762fe4412296276fe922508b88d1689d4ff83dc535fe4f2ec3e33fe1b9",
    "2e55e0d2debcb9770c6565a14ed8f3837e2fcb1f19b19b8e714e8302208deadf",
    "6e7dfa14a0ec88ccf3b0f7b34e36830605553e92f4801a48ca198aeb9bbec998"
]
PRODUCT_PATCHES = [
    "21e9c18bfb6f7809c474e126d829e61d4e8b3a0a224c836899c35d73afa7563b",
    "96b1644de11feabeed1b777a5cabc88ddfbdb0aa531c257450233d1a4f84e318",
    "1f5b6d5ece63d22a2c1ce0cfe27c014c0ebd5e371642a89dab46d73e776540cf",
    "42f6589dcc51a317ff6d1103e5cf10cfc84e7f9637145dfed679557393840bb0",
    "b1b0c2672d69e54c7eef80dda3dc949c80307d092f538378a983652016222576",
    "14472280165527b70fad4fc82e9eaa908ace17c05141e6e45994756352f8b116"
]
POST = {
    "crates/core/src/held.rs": "9baf831e91b0340c473455b8d89c73a4ff7eb46a55e20ef915fab1dd0e07a93d",
    "crates/core/src/slow_gpu_hold_tests.rs": "a431b81ba09d06124b753d1f09bbb72636257a0abe1855bfc2a6ac3da400b549",
    "crates/core/src/studio.rs": "aad920a82e1c163df94973074d8b7db7507fcf954d50857f8e18b84337b8d205",
    "crates/gpu/src/canvas.rs": "39c51aa90bb253578647d91d14694f6c5c3cbf904fc81939d6284fc880115cb3",
    "crates/gpu/src/canvas/smudge.rs": "9ee7b434a9a237853c6a3b8fbe88f0e5d67e99a2b268176ecb1c6a53ea2a0517",
    "crates/gpu/src/lib.rs": "23b54ae698918f15dbd1773257b8ff8245039ac5e307cf23f9b7c9a461ab6be5",
    "crates/gpu/src/sent.rs": "4541b03dbbf98f5a3e18be5863415876fd2a29dd6f61975022b9d1a2181f6c7e",
    "crates/gpu/src/shaders/smudge.wgsl": "52a35c59c08da5314452af5d426b80607e48d3e24e32e7041c67ff4719227fcb",
    "crates/gpu/src/shaders/smudge_compute.wgsl": "a6037e5c6c295f5f411b1303428f3bccc0ddb73164983bc4dd12d5ca9635342a",
    "crates/gpu/src/shaders/smudge_frag.wgsl": "f84fb20a77ee720b4f918f6c76542871af433c2d2388ff8a7262fe9688136bb0",
    "crates/gpu/src/shaders/smudge_resident.wgsl": "b82482abf9e21b78eed92f0ff0d4d67d8e23d5f332e0e1d12ae4cb6e7d9d63f2"
}
PRE_BLOBS = {
    "crates/core/src/held.rs": "fdf79f305b6f416a369041471a054047644e0af0",
    "crates/core/src/slow_gpu_hold_tests.rs": "3ceb84831ae76502f9fd632d0853c4e54233cf65",
    "crates/core/src/studio.rs": "6c18d8411421bf0b44352173203cd18745c22be8",
    "crates/gpu/src/canvas.rs": "9f0101da1cd0125ce4e410d6881c3f960815b8ac",
    "crates/gpu/src/canvas/smudge.rs": "08cf5cd501e04cfb4c1b5f11b6f34f40b9a6d77f",
    "crates/gpu/src/lib.rs": "92b0531052256b514696e3cdbd4bd3c22305e899",
    "crates/gpu/src/sent.rs": "0b579a04e981a17f133d2e2e3141d33429fcb7de",
    "crates/gpu/src/shaders/smudge.wgsl": "dc0989376abd97e8dc3c4ee5ca2d34a5d799b117",
    "crates/gpu/src/shaders/smudge_compute.wgsl": "5d2170bcfba9963db6758e5a38b69f5e9aaf5b7b",
    "crates/gpu/src/shaders/smudge_frag.wgsl": "7df600e7c89291aa38457b3558296104b7eb34ec",
    "crates/gpu/src/shaders/smudge_resident.wgsl": "9e70499a6ea4f0d2660e92a4d14d92859c8f480f"
}
POST_BLOBS = {
    "crates/core/src/held.rs": "e6980e353f62a32afc9e6f1636e3682f0a671a86",
    "crates/core/src/slow_gpu_hold_tests.rs": "c997d9ace7a5eff3775cda36bed7137b5bcaf736",
    "crates/core/src/studio.rs": "31fc72bf39e907dd0541df64c48088cffe7e2596",
    "crates/gpu/src/canvas.rs": "ca9176b0fa3b176dfe920d48c1870924c8e72b10",
    "crates/gpu/src/canvas/smudge.rs": "85144b7502c06a01118bd31be33feb18cf1b6b14",
    "crates/gpu/src/lib.rs": "e707831f1f3dcc9d4f1c272746cfdb498fb89b1c",
    "crates/gpu/src/sent.rs": "0718c95dedc1b217b988fc612c650d282e26fa9e",
    "crates/gpu/src/shaders/smudge.wgsl": "c0a9ee9c9f7f60f4c404625526a847f63dbafc98",
    "crates/gpu/src/shaders/smudge_compute.wgsl": "ffe61436c54140c71d6d03b825a30beb75f2ffea",
    "crates/gpu/src/shaders/smudge_frag.wgsl": "bb593698b51e6a95a51e1fbe4a13dd14257038bc",
    "crates/gpu/src/shaders/smudge_resident.wgsl": "ee315c2aa0e7fee74c5a34ba749910318a577983"
}
WET_FILES = [
    "crates/core/src/studio.rs",
    "crates/gpu/src/canvas/smudge.rs",
    "crates/gpu/src/shaders/smudge.wgsl",
    "crates/gpu/src/shaders/smudge_compute.wgsl",
    "crates/gpu/src/shaders/smudge_frag.wgsl",
    "crates/gpu/src/shaders/smudge_resident.wgsl"
]
HELPERS = {
    "ci_core_observe.py": "d94033e567f4b9c2db4e4796614ac7959a792539c7de4c72d7cf5e771465f8f9",
    "ci_rust_shards.py": "f9260d47ed508792e98254a92d31c633383377095c09fc665c2bc35674d340e2"
}
SLOW = 'slow_gpu_hold_tests::on_a_slow_gpu_the_interface_and_touches_never_wait_on_its_backlog'
PAD = 'brush_panel_tests::a_studio_slider_dragged_shows_on_the_drawing_pad_as_it_moves'
ENV = {'WGPU_BACKEND':'vulkan','PROCRAFT_REQUIRE_SOFTWARE_VULKAN':'1','RUST_TEST_THREADS':'1'}
SETUP = ('adapter','adapter_list','adapter_ignored','list','ignored')
RUNS = ('off','on','pad_off','pad_on')
ALL = SETUP + RUNS
MIB = 1 << 20
FLOOR = 4096*MIB
TOOLCHAIN = '1.99.0-x86_64-unknown-linux-gnu'
BUILD_TIMEOUT = 2040
SETUP_TIMEOUT = 24
SLOW_TIMEOUT = 180
TIMEOUT = 300
COLLECTION_LIMIT = 3120
def child_limit(k):
    return TIMEOUT if k in ('pad_off','pad_on') else SLOW_TIMEOUT if k in RUNS else SETUP_TIMEOUT
def remaining(deadline,cap):
    budget=min(cap,(deadline-now())//1_000_000_000)
    need(budget>0,'collection watchdog')
    return budget
def now():
    return time.clock_gettime_ns(time.CLOCK_MONOTONIC)
def need(ok, why):
    if not ok: raise ValueError(why)
def sha(data):
    return hashlib.sha256(data).hexdigest()
def encode(obj):
    return (json.dumps(obj,sort_keys=True,allow_nan=False,separators=(',',':'))+'\n').encode()
def save(p,data):
    with p.open('xb') as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
def module(name, path, raw, pin):
    need(sha(raw)==pin, 'untrusted helper '+name)
    mod=types.ModuleType(name)
    mod.__file__=str(path)
    sys.modules[name]=mod
    exec(compile(raw,str(path),'exec'),mod.__dict__)
    return mod
def validator_code(raw):
    need(sha(raw)==VALIDATOR,'lane 5 archive mismatch')
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        need(sha(z.read('joined-validator.patch'))==VALIDATOR_PATCH,'parser patch')
        src=z.read('tools/validate_joined_hold.py')
        test=z.read('tools/test_validate_joined_hold.py')
        need(len(z.namelist())==len(set(z.namelist())) and sha(test)==VALIDATOR_TEST
             and sha(src)==VALIDATOR_SOURCE,'validator member')
    return src

def check_profile(raw):
    need(sha(raw)==VALIDATOR_PROFILE,'validator external profile')

def load_validator(archive):
    src=validator_code(archive.read_bytes())
    v=module('validate_joined_hold',archive,src,VALIDATOR_SOURCE)
    need((v.SCHEMA,v.SOURCE_TREE)==(SCHEMA,SOURCE_TREE) and
         v.COMPANIONS=={'canvas.rs:14144:30','canvas.rs:17175:30'} and
         v.WAIT_SITES=={'layers.rs:608:30','transform.rs:1038:21'},'validator profile')
    need((v.BASE,v.TREE,v.LOCK,v.PATCHES,v.NAME,v.ENV)==(BASE,TREE,LOCK,PATCHES,SLOW,ENV),'validator contract')
    return v

def load_tools(root,archive):
    approved()
    v=load_validator(archive)
    def load(name):
        file=root/'tools'/(name+'.py')
        return module(name,file,file.read_bytes(),HELPERS[file.name])
    shards=load('ci_rust_shards')
    observe=load('ci_core_observe')
    need(observe.CASES['slow-hold']==(SLOW,'PROCRAFT_FLIGHT_TRACE') and
         observe.PAD_CASES['pad-slider']==(PAD,'PROCRAFT_PAD_REPLAY_TRACE'),'original test selectors')
    return v,shards,observe

def pin(v,n):
    need(type(v) is str and re.fullmatch('[0-9a-f]{'+str(n)+'}',v) and len(set(v))>1,'missing approved pin')

def approved():
    pin(SOURCE_COMMIT,40)
    need(SOURCE_COMMIT!=BASE,'stage cannot be diagnostic commit')
    for x in (VALIDATOR,VALIDATOR_PATCH,VALIDATOR_SOURCE,VALIDATOR_TEST,VALIDATOR_PROFILE):pin(x,64)
    need(len(set(POST))==11 and set(POST)==set(PRE_BLOBS)==set(POST_BLOBS) and
         len(set(WET_FILES))==6 and set(WET_FILES)<set(POST) and
         len(PRODUCT_PATCHES)==6 and len(PATCHES)==3,'composition')

def source_record():
    return dict(commit=SOURCE_COMMIT,tree=SOURCE_TREE,stage_commit=BASE,stage_tree=TREE,
                expected_validator_profile_sha256=VALIDATOR_PROFILE,
                product_tree=PRODUCT_TREE,product_patches=PRODUCT_PATCHES,patches=PATCHES,
                lock_sha256=LOCK,postimages=POST,tools=HELPERS)

def git_id(kind,raw):
    return hashlib.sha1(kind+b' '+str(len(raw)).encode()+b'\0'+raw).hexdigest()

def tree_id(files):
    # Git trees order directories as if followed by '/'. Only regular tracked files.
    dirs={b'':{}}
    for path,(mode,oid) in files.items():
        parent,_,name=path.rpartition(b'/')
        dirs.setdefault(parent,{})[name]=(mode,oid)
        while parent and parent.rpartition(b'/')[0] not in dirs:
            parent=parent.rpartition(b'/')[0]
            dirs[parent]={}
    for path in sorted(dirs,key=len,reverse=True):
        entries=dirs[path]
        raw=b''.join(mode+b' '+name.rstrip(b'/')+b'\0'+bytes.fromhex(oid)
                     for name,(mode,oid) in sorted(entries.items()))
        oid=git_id(b'tree',raw)
        if not path:return oid
        parent,_,name=path.rpartition(b'/')
        dirs[parent][name+b'/']=(b'40000',oid)

def inventory(raw):
    need(raw.endswith(b'\0'),'tree framing')
    files={}
    for row in raw[:-1].split(b'\0'):
        header,path=row.split(b'\t',1)
        mode,kind,oid=header.split()
        need(mode in (b'100644',b'100755') and kind==b'blob' and re.fullmatch(b'[0-9a-f]{40}',oid)
             and path not in files and not set(path.split(b'/'))&{b'',b'.',b'..',b'.git'},'tracked entry')
        files[path]=(mode,oid.decode())
    return files

def composition(files):
    need(len(files)==INVENTORY_SIZE and tree_id(files)==SOURCE_TREE,'parent inventory')
    stage=files.copy()
    for name,h in POST_BLOBS.items():
        key=name.encode()
        need(files.get(key)==(b'100644',h) and h!=PRE_BLOBS[name],'overlay identity')
        stage[key]=(b'100644',PRE_BLOBS[name])
    need(tree_id(stage)==TREE,'unapproved path changes')
    stage.update({n.encode():files[n.encode()] for n in WET_FILES})
    need(tree_id(stage)==PRODUCT_TREE,'product inventory')

def batch_checkout(git,files):
    # Verify the unfiltered object and derive the only allowed physical translation.
    need(files.get(BATCH)==(b'100644',BATCH_OID) and
         files.get(b'.gitattributes')==(b'100644',ATTR_OID),'batch or attributes identity')
    attrs={'text':'set','eol':'crlf','crlf':'unspecified','filter':'unspecified',
           'working-tree-encoding':'unspecified','ident':'unspecified'}
    raw=git('check-attr','--cached','-z',*attrs,'--',BATCH.decode())
    need(raw==b''.join(BATCH+b'\0'+k.encode()+b'\0'+v.encode()+b'\0' for k,v in attrs.items()),
         'unexpected batch attributes')
    blob=git('cat-file','blob',BATCH_OID)
    need(len(blob)==2843 and blob.count(b'\n')==94 and b'\r' not in blob and
         git_id(b'blob',blob)==BATCH_OID and sha(blob)==BATCH_RAW,'batch repository bytes')
    expected=blob.replace(b'\n',b'\r\n')
    need(len(expected)==2937 and sha(expected)==BATCH_PHYSICAL,'batch checkout identity')
    return expected

def verify_files(root,files,git):
    batch=batch_checkout(git,files)
    remaining=set(files)
    parents={b''}
    for name in files:
        d=name.rpartition(b'/')[0]
        while d not in parents:
            parents.add(d)
            d=d.rpartition(b'/')[0]
    exact={**POST,'Cargo.lock':LOCK,**{'tools/'+k:v for k,v in HELPERS.items()}}
    need(all(k.encode() in files for k in exact),'missing required file')
    def visit(folder,rel):
        with os.scandir(folder) as entries:
            for entry in entries:
                if not rel and entry.name=='.git':continue
                name=rel+os.fsencode(entry.name)
                if entry.is_dir(follow_symlinks=False):
                    need(name in parents,'unexpected directory')
                    visit(entry.path,name+b'/')
                    continue
                need(name in remaining and entry.is_file(follow_symlinks=False),'extra file or symlink')
                remaining.remove(name)
                mode,oid=files[name]
                st=entry.stat(follow_symlinks=False)
                need(stat.S_IMODE(st.st_mode)==int(mode[-3:],8) and st.st_nlink==1,'mode or alias')
                if name==BATCH:
                    with open(entry.path,'rb') as fp:
                        need(st.st_size==len(batch) and fp.read(len(batch)+1)==batch,'batch working bytes')
                    continue
                full=hashlib.sha1(b'blob '+str(st.st_size).encode()+b'\0')
                extra=hashlib.sha256() if os.fsdecode(name) in exact else None
                with open(entry.path,'rb') as fp:
                    while buf:=fp.read(1024*1024):
                        full.update(buf)
                        if extra:extra.update(buf)
                need(full.hexdigest()==oid,'working bytes')
                if extra:need(extra.hexdigest()==exact[os.fsdecode(name)],'source SHA-256')
    visit(root,b'')
    need(not remaining,'incomplete checkout')

def source(root):
    pin(SOURCE_COMMIT,40)
    meta=root/'.git'
    need(root.resolve()==root and meta.is_dir() and not meta.is_symlink(),'independent checkout')
    def git(*args):
        return subprocess.check_output(['/usr/bin/git','--no-optional-locks','--no-replace-objects',*args],
            cwd=root,timeout=60,env=dict(PATH='/usr/bin:/bin',LC_ALL='C',GIT_CONFIG_NOSYSTEM='1',
                GIT_CONFIG_GLOBAL='/dev/null',GIT_NO_LAZY_FETCH='1',GIT_ALLOW_PROTOCOL='',
                GIT_ATTR_NOSYSTEM='1',GIT_TERMINAL_PROMPT='0'))
    def head():
        keys=git('config','--local','--name-only','--list','-z').lower().split(b'\0')
        need(b'core.attributesfile' not in keys and not os.path.lexists(meta/'info'/'attributes'),
             'local attribute override')
        need(not any(k.startswith((b'credential.',b'http.',b'include.',b'includeif.')) for k in keys),
             'unexpected local credential or include configuration')
        need(git('rev-parse','--show-toplevel')==os.fsencode(root)+b'\n','checkout root')
        need(git('rev-parse','HEAD','HEAD^{tree}')==(SOURCE_COMMIT+'\n'+SOURCE_TREE+'\n').encode(),'unapproved HEAD')
        need(git_id(b'commit',git('cat-file','commit',SOURCE_COMMIT))==SOURCE_COMMIT,'commit object')
    head()
    files=inventory(git('ls-tree','-rz','--full-tree',SOURCE_COMMIT))
    composition(files)
    index=b''.join(mode+b' '+oid.encode()+b' 0\t'+p+b'\0' for p,(mode,oid) in sorted(files.items()))
    need(git('ls-files','--stage','-z')==index,'staged or sparse entries')
    need(git('ls-files','-v','-z')==b''.join(b'H '+p+b'\0' for p in sorted(files)),'index flags')
    verify_files(root,files,git)
    head()
    return source_record()

def separate(root,driver,archive,out):
    need(all(not a.is_relative_to(b) and not b.is_relative_to(a)
             for a,b in ((root,driver),(root,out),(out,driver))),'overlapping source, driver or output')
    need(not archive.is_relative_to(root) and not archive.is_relative_to(out),'overlapping validator')

def clean_env(root,out,initial):
    need(all(initial.get(k)==v for k,v in ENV.items()),'require serial CPU Vulkan selectors')
    for k in initial:
        if k.startswith(('PROCRAFT_','WGPU_','MENRVA_','RUST_TEST_')) and k not in ENV and k!='MENRVA_MIGRATION_WITNESS_DIR':
            raise ValueError('inherited tracing or selector')
    # Deliberately allowlist. Host credentials and workflow tokens do not enter children.
    env={k:initial[k] for k in ['PATH','LANG','LC_ALL','RUSTUP_HOME'] if k in initial}
    if 'RUSTUP_HOME' not in env:
        env['RUSTUP_HOME']=str(Path(initial['HOME'])/'.rustup')
    toolbin=Path(env['RUSTUP_HOME'])/'toolchains'/TOOLCHAIN/'bin'
    need(toolbin.is_absolute() and os.pathsep not in str(toolbin),'toolchain location')
    env.update(RUSTUP_TOOLCHAIN=TOOLCHAIN,PATH=str(toolbin)+os.pathsep+env['PATH'],
               RUSTC=str(toolbin/'rustc'))
    env.update(ENV,HOME=str(out/'home'),CARGO_HOME=str(out/'cargo'),CARGO_INCREMENTAL='0',CARGO_TARGET_DIR=str(out/'target'),XDG_RUNTIME_DIR=str(out/'runtime'),
               MENRVA_MIGRATION_WITNESS_DIR=str(out/'witness'),TMPDIR=str(out/'tmp'))
    return env

def resources(paths,build=False):
    # A sampled guard with margin, not a reservation or wall-time guarantee.
    available=min(shutil.disk_usage(path).free for path in paths)
    mem=int(re.search(r'^MemAvailable:\s+(\d+)',Path('/proc/meminfo').read_text(),re.M)[1])*1024
    cg=Path('/sys/fs/cgroup')
    if (cg/'memory.max').is_file():
        cap=(cg/'memory.max').read_text().strip()
        if cap!='max':
            reclaim=int(re.search(r'^inactive_file (\d+)',(cg/'memory.stat').read_text(),re.M)[1])
            mem=min(mem,int(cap)-int((cg/'memory.current').read_text())+reclaim)
    need(available>=FLOOR+(2048 if build else 512)*MIB and mem>=(1024 if build else 512)*MIB,
         'resource guard')
    return [available,mem]

def child(argv,cwd,env,watch,seconds,cap):
    # Linux session per command. Read both raw streams concurrently, before decoding.
    minimum=watch()
    start=now()
    p=subprocess.Popen(argv,env=env,cwd=cwd,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                       stderr=subprocess.PIPE,start_new_session=True,close_fds=True)
    buffers={s:bytearray() for s in ['stdout','stderr']}
    dropped=dict.fromkeys(buffers,0)
    eof=dict.fromkeys(buffers,False)
    reason=None
    next_probe=start
    def terminate():
        try:os.killpg(p.pid,signal.SIGKILL)
        except ProcessLookupError:pass
    with selectors.DefaultSelector() as sel:
        for key in buffers:sel.register(getattr(p,key),selectors.EVENT_READ,key)
        try:
            while sel.get_map() or p.poll() is None:
                t=now()
                if t-start>seconds*1_000_000_000:
                    reason='watchdog';break
                if t>=next_probe:
                    try: minimum=list(map(min,minimum,watch()))
                    except (ValueError,OSError):
                        reason='resource';break
                    next_probe=t+500_000_000
                for item,_ in sel.select(0.05):
                    key=item.data
                    chunk=os.read(item.fd,65536)
                    if not chunk:
                        eof[key]=True
                        sel.unregister(item.fileobj)
                        continue
                    room=cap-len(buffers[key])
                    buffers[key].extend(chunk[:room])
                    dropped[key]+=max(0,len(chunk)-room)
            if not reason:
                try:os.killpg(p.pid,0)
                except ProcessLookupError:pass
                else:reason='leftover-process-group'
        finally:
            if reason or p.poll() is None:terminate()
            p.wait(timeout=10)
            p.stdout.close()
            p.stderr.close()
    try:os.killpg(p.pid,0)
    except ProcessLookupError:gone=True
    else:gone=False
    end=now()
    if not reason and end-start>seconds*1_000_000_000:reason='watchdog'
    record=dict(pid=p.pid,code=p.returncode,start_ns=start,end_ns=end,reason=reason,
                group_gone=gone,minimum_bytes=minimum)
    for key,b in buffers.items():
        record[key]=dict(bytes=len(b),sha256=sha(b),overflow=dropped[key]>0,dropped=dropped[key],eof=eof[key])
    return record,{k:bytes(v) for k,v in buffers.items()}

def complete(r):
    return r['reason'] is None and r['group_gone'] is True and all(
        r[k]['eof'] is True and r[k]['dropped']==0 and r[k]['overflow'] is False for k in ('stdout','stderr'))

def pinned_versions():
    # Only installed binaries. No fallback to a proxy, the ambient default or a download.
    toolbin=Path(os.environ['RUSTUP_HOME'])/'toolchains'/TOOLCHAIN/'bin'
    need(toolbin.is_absolute() and os.environ['RUSTUP_TOOLCHAIN']==TOOLCHAIN and
         os.environ['RUSTC']==str(toolbin/'rustc'),'toolchain environment')
    for name in ('cargo','rustc'):
        binary=toolbin/name
        need(not binary.is_symlink() and binary.is_file() and shutil.which(name)==str(binary),
             'missing or shadowed installed tool')
    rust=subprocess.check_output([str(toolbin/'rustc'),'-Vv'],text=True,timeout=12)
    cargo=subprocess.check_output([str(toolbin/'cargo'),'-V'],text=True,timeout=12)
    need(rust.startswith('rustc 1.99.0 (b940084d7 ') and 'host: x86_64-unknown-linux-gnu' in rust
         and cargo.startswith('cargo 1.99.0 '),'toolchain drift')
    return rust,cargo

def build_child():
    # No second Cargo adapter invocation. Use the same workspace artifact validator.
    root=Path.cwd()
    name='ci_rust_shards'
    f=root/'tools'/(name+'.py')
    s=module(name,f,f.read_bytes(),HELPERS[f.name])
    rust,cargo=pinned_versions()
    meta,expected=s.workspace()
    gpu=[(p,t) for p in meta['packages'] if p['name']=='menrva-gpu' and p['id'] in meta['workspace_members']
         for t in p['targets'] if t['name']=='gpu_choice' and t['kind']==['test']]
    need(len(gpu)==1,'gpu_choice target')
    p,t=gpu[0]
    expected[p['id'],t['name'],t['src_path']]=(p,t)
    need(Path(meta['target_directory']).resolve()==Path(os.environ['CARGO_TARGET_DIR']).resolve(),'target drift')
    selectors=['--lib','--bins','--test','gpu_choice']
    artifacts,env=s.build_targets(meta,expected,selectors)
    info=dict(rust=rust,cargo=cargo,command=s.CARGO_TEST+selectors+['--no-run','--message-format=json'],
              loader=env['LD_LIBRARY_PATH'])
    for key,package,target in [('core','menrva-core','menrva_core'),('adapter','menrva-gpu','gpu_choice')]:
        matches=[a for a in artifacts if a[0]['name']==package and a[1]['target']['name']==target]
        need(len(matches)==1,'ambiguous executable')
        pkg,event,path=matches[0]
        if key=='core':need(event['features']==[],'core feature drift')
        info[key]=dict(path=str(path),package=pkg['id'],target=target,features=event['features'],
                       cwd=str(Path(pkg['manifest_path']).parent))
    print('ONE_BUILD='+encode(info).decode(),flush=True)

def build_message(data,v):
    lines=[l for l in data.splitlines() if l.startswith(b'ONE_BUILD=')]
    need(len(lines)==1,'missing build provenance')
    return json.loads(lines[0][10:],object_pairs_hook=v.unique)

def spec(v,k):
    trace={'on':'PROCRAFT_FLIGHT_TRACE','pad_on':'PROCRAFT_PAD_REPLAY_TRACE'}.get(k)
    env=dict(ENV)
    if trace:env[trace]='1'
    args=v.SPECS[k] if k in v.SPECS else ['--test-threads=1','--color','never','--format','pretty','--exact',PAD,'--show-output']
    return list(args),env

def raw(out,k,stream,r,limit):
    path=out/(k+'.'+stream)
    need(not path.is_symlink() and path.is_file() and path.stat().st_size<=limit,'stream file')
    b=path.read_bytes()
    meta=dict(bytes=len(b),sha256=sha(b),eof=True,dropped=0,overflow=False)
    need(encode(meta)==encode(r[stream]),'stream integrity')
    return b

def setup(v,out,records):
    for k in SETUP:
        r=records[k]
        need(complete(r) and r['code']==0,'setup '+k)
        need(not raw(out,k,'stderr',r,v.LIMIT),'setup stderr')
    logs={k:v.text(raw(out,k,'stdout',records[k],v.LIMIT)) for k in SETUP}
    need(logs['adapter_list']==v.ADAPTER_OTHER+': test\nreport_headless_adapter: test\n' and
         logs['adapter_ignored']=='report_headless_adapter: test\n','GPU inventory')
    check_adapter(logs['adapter'])
    filtered=v.inventory(logs['list'],logs['ignored'])
    need(logs['list'].splitlines().count(PAD+': test')==1 and PAD+': test' not in logs['ignored'].splitlines(),'missing pad')
    return filtered

def check_adapter(txt):
    need(re.fullmatch(r'\nrunning 1 test\ntest report_headless_adapter \.\.\. Headless adapter: llvmpipe [^\n]+ \(Vulkan, Cpu\), [^\n]+\nok\n\ntest result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in [0-9]+\.[0-9]{2}s\n\n',txt),'software Vulkan adapter')

def pad_case(lib,stdout,stderr,code,filtered,traced):
    v,s,o=lib
    limit=o.pad_limit('pad-slider',traced)
    need(max(len(stdout),len(stderr))<=limit,'pad byte budget')
    txt,err=v.text(stdout),v.text(stderr)
    need(not any(o.PAD_MARKER.search(l) for l in err.splitlines()) and not any(k in err+txt for k in ('FLIGHT ','HOLD JOIN','HOLD PACE')),'foreign trace')
    body,passed=o.share_named_capture(txt,filtered,code,PAD)
    statuses=s.test_statuses(txt,[PAD],set(),filtered+1)
    if passed:
        s.require_success(statuses,code)
        o.check_pad_success(PAD,txt,filtered)
    lines=o.check_pad_trace('pad-slider',txt,traced)
    work=[]
    if traced:
        positions=[i for i,l in enumerate(lines) if l.startswith('PAD REPLAY a_frame=')]
        need(len(positions)==2,'two replay sections')
        for j,start in enumerate(positions):
            header=lines[start]
            base=int(re.search(r'drag_base=(\d+)',header)[1])
            end=positions[1] if j==0 else len(lines)-2
            asks=lines[start+1:end]
            ids=[int(re.match(r'PAD REPLAY ask=(\d+)',l)[1]) for l in asks]
            need(ids==sorted(set(ids)) and base>0 and ids[0]==base and ids[-1]==base+121,'request order or reset')
            final=base+120
            dense=[l for l in asks if l.startswith(f'PAD REPLAY ask={final} newest={final} result=shown abandoned=false ')]
            need(len(dense)==1 and 'published_after_drag=Some(' in dense[0],'missing final dense generation')
            stats={k:int(re.search(r'\b'+k+r': (\d+)',dense[0])[1]) for k in ('calls','submissions','stamp_work','wet_pixels')}
            need(min(stats.values())>0,'missing wet work')
            work.append(dict(ask=final,**stats))
    details=[]
    for row in lines[-2:]:
        data=[Decimal(x) for x in re.findall(r'\d+(?:\.\d+)?',row)]
        need(len(data)==14 and data[2]>0,'missing actual pad renders')
        first,done,count,frame,delta,tried=data[0],data[7],data[4],data[8],data[11]-data[10],data[12]
        def exceeds(n,lo,cap):
            return 'over' if n-Decimal(lo)>Decimal(cap) else 'within' if n+Decimal(lo)<=Decimal(cap) else 'rounded-boundary'
        result=dict(first=exceeds(first,'.5',2000),done=exceeds(done,'.5',3000),
                    updates='within' if count>=1 else 'below',frame=exceeds(frame,'.05',33),
                    ink_delta=exceeds(delta,1,'83.333330'),tried=exceeds(tried,'.5',200))
        details.append(dict(values_ms_or_count=list(map(str,[first,done,count,frame,delta,tried])),
                            assessments=result,frames_slept=int(data[13]),under_way='being drawn again: true' in row))
    if passed:
        result=details[1]
        need(not set(result['assessments'].values())&{'over','below'} and result['frames_slept']==0,'contradictory success')
    return dict(exit=code,passed=passed,work=work,arms=details,
                pixel_fidelity=None,displayed_generation=None,seed_sequence=None,
                consumed_frame=None,early_cancellation_reason=None,pad6_available=False)

def manifest(v,info,recs):
    m=dict(schema=SCHEMA,commit=BASE,tree=TREE,source_tree=SOURCE_TREE,lock_sha256=LOCK,patches=PATCHES,toolchain='1.99.0',
           clock='linux-std-instant-ns',core_sha256=info['core']['sha256'],
           adapter_sha256=info['adapter']['sha256'],children={})
    for key in (*SETUP,'off','on'):
        if key in recs:
            m['children'][key]={k:recs[key][k] for k in ('args','env','executable','code','start_ns','end_ns','stdout','stderr')}
    return m

def bind(v,info,records):
    need(set(records)==set(ALL),'missing or extra children')
    end=0
    pids=set()
    for k in ALL:
        r=records[k]
        need(type(r['pid']) is int and r['pid']>0 and r['pid'] not in pids,'child identity')
        pids.add(r['pid'])
        need(type(r['start_ns']) is type(r['end_ns']) is int and end<=r['start_ns']<r['end_ns'],'child order')
        end=r['end_ns']
        need(type(r['code']) is int and r['code'] in ((0,101) if k in RUNS else (0,)) and complete(r),'abnormal child')
        need((r['args'],r['env'])==spec(v,k),'selectors')
        need(r['end_ns']-r['start_ns']<=child_limit(k)*10**9,'elapsed time exceeds watchdog')
        entity=info['adapter' if k.startswith('adapter') else 'core']
        need(r['executable']==entity['sha256']==r['sha_after'] and r['cwd']==entity['cwd'],'identity changed')

def outcome(records,verified=False,supplemental=False):
    if any(r.get('code')==101 for r in records.values()):return 101
    if not verified or set(records)!=set(ALL) or any(r.get('code')!=0 or not complete(r) for r in records.values()):return 2
    return 1 if supplemental else 0

def evaluate(lib,out,info,records,anchor):
    v,s,o=lib
    bind(v,info,records)
    for k,r in records.items():need((out/(k+'.json')).read_bytes()==encode(r),'child receipt drift')
    expected=encode(manifest(v,info,records))
    need(sha(expected)==anchor and (out/'manifest.json').read_bytes()==expected,'independent manifest binding')
    filtered=setup(v,out,records)
    result={}
    failures=[]
    # Validate each independent capture even after a different evidence group failed.
    for k in ('pad_off','pad_on'):
        try:
            r=records[k]
            limit=o.pad_limit('pad-slider',k=='pad_on')
            result[k]=pad_case(lib,raw(out,k,'stdout',r,limit),raw(out,k,'stderr',r,limit),
                               r['code'],filtered,k=='pad_on')
        except Exception as ex:
            failures.append(k+':'+type(ex).__name__)
    try:
        joined=v.validate(out,anchor)
        result['slow']=joined
        for k in ('off','on'):
            need(joined[k]['exit']==records[k]['code'],'slow child code')
    except Exception as ex:
        failures.append('slow:'+type(ex).__name__)
    supplemental=not failures and any(result['slow'][k]['supplemental_pair_over_50ms'] for k in ('off','on'))
    return outcome(records,not failures,supplemental),dict(reports=result,invalid=failures,release_qualified=False,
        timing_qualified=False,pad6_qualified=False)

def run_sequence(launch,admit):
    records={}
    for k in ALL:
        r=launch(k)
        records[k]=r
        # Continue across assertion failures, malformed evidence, truncations and reaped watchdog expiries.
        # Stop on compromised provenance, inadequate resources, startup failures or an unreaped group.
        if not r['group_gone'] or r['reason']=='resource' or r.get('executable')!=r.get('sha_after'):
            break
        if k==SETUP[-1]:
            admit(records)
    return records

def provisional(lib,out,recs):
    # Emit only parsed numeric data. No private paths, arbitrary child text or success verdict.
    print('Legacy pad trace only. Unknown seed sequence, consumed frame, displayed generation and pixel fidelity.',flush=True)
    for k in ('pad_off','pad_on'):
        try:
            r=recs[k]
            need(complete(r),'incomplete')
            limit=lib[2].pad_limit('pad-slider',k=='pad_on')
            result=pad_case(lib,raw(out,k,'stdout',r,limit),raw(out,k,'stderr',r,limit),
                            r['code'],setup(lib[0],out,recs),k=='pad_on')
            print('Unverified pad metrics',k,'exit',r['code'],
                  'first_ms settle_ms updates frame_ms ink_delta_ms stroke_ms',
                  encode(result['arms']).decode().strip(),flush=True)
        except Exception as ex:
            print('Unavailable pad metrics',k,type(ex).__name__,flush=True)

def collect(lib,root,out,profile,deadline):
    check_profile(profile)
    v,s,o=lib
    need(sys.platform=='linux' and sys.flags.isolated and sys.dont_write_bytecode,'use Linux python3 -I -B')
    need(not out.is_relative_to(root),'private output must be outside source')
    need(not out.exists(),'fresh output directory required')
    src=source(root)
    print('Source',SOURCE_COMMIT,SOURCE_TREE,'stage',BASE,'product',PRODUCT_TREE,flush=True)
    env=clean_env(root,out,os.environ)
    resources([root,out.parent],True)
    out.mkdir(mode=0o700)
    for n in ('target','runtime','tmp','witness','home','cargo'):(out/n).mkdir(mode=0o700)
    paths=[root,out,Path(env.get('CARGO_HOME',env['HOME']))]
    fingerprint=sha(Path(__file__).read_bytes())
    bundle=dict(schema=2,source=src,validator_sha256=VALIDATOR,supervisor_sha256=fingerprint,
                validator_profile_sha256=sha(profile),
                selector_env={**ENV,'CARGO_INCREMENTAL':'0'},records={},diagnostic_only=True)
    recs=bundle['records']
    try:
        cmd=[sys.executable,'-I','-B','-c',
             "import runpy,sys;runpy.run_path(sys.argv[1])['build_child']()",str(Path(__file__).resolve())]
        build,streams=child(cmd,root,env,lambda:resources(paths,True),remaining(deadline,BUILD_TIMEOUT),64*MIB)
        for k,b in streams.items():save(out/('build.'+k),b)
        bundle['build']=build
        need(complete(build) and build['code']==0,'build failed or incomplete')
        info=build_message(streams['stdout'],v)
        bundle['info']=info
        for tag,folder in [('core','core'),('adapter','gpu')]:
            item=info[tag]
            binary=Path(item['path'])
            need(binary.resolve()==binary and binary.is_relative_to(out/'target') and
                 Path(item['cwd'])==root/'crates'/folder,'artifact path')
            item['identity'],item['sha256']=o.share_binary_identity(binary)
        need(info['core']['sha256']!=info['adapter']['sha256'],'same binary')
        need(source(root)==src,'source drift after build')
        pretest=resources(paths)[0]
        print('Pretest minimum free bytes',pretest,flush=True)
        need(pretest>=8192*MIB,'pretest disk guard')
        def launch(k):
            need(source(root)==src,'source drift before '+k)
            args,projection=spec(v,k)
            entity=info['adapter' if k.startswith('adapter') else 'core']
            binary=Path(entity['path'])
            ident=(entity['identity'],entity['sha256'])
            need(o.share_binary_identity(binary)==ident,'binary drift before '+k)
            runtime=dict(env,**projection,LD_LIBRARY_PATH=info['loader'],CARGO_MANIFEST_DIR=entity['cwd'])
            cap=o.pad_limit('pad-slider',k=='pad_on') if k.startswith('pad_') else v.LIMIT
            r,streams=child([str(binary),*args],entity['cwd'],runtime,lambda:resources(paths),
                            remaining(deadline,child_limit(k)),cap)
            r.update(args=args,env=projection,executable=ident[1],cwd=entity['cwd'],sha_after=None)
            recs[k]=r
            for key,data in streams.items():save(out/(k+'.'+key),data)
            try:
                if o.share_binary_identity(binary)==ident:r['sha_after']=ident[1]
            finally:
                save(out/(k+'.json'),encode(r))
                print(k,'pid',r['pid'],'exit',r['code'],'capture_complete',complete(r),flush=True)
            return r
        run_sequence(launch,lambda records:setup(v,out,records))
        # Preserve the manifest of attempted work even when subsequent checks reject it.
        committed=encode(manifest(v,info,recs))
        bundle['manifest_sha256']=sha(committed)
        save(out/'manifest.json',committed)
        need(source(root)==src and sha(Path(__file__).read_bytes())==fingerprint,'source or supervisor changed')
        bind(v,info,recs)
        need(now()<=deadline,'collection deadline')
        bundle['complete']=True
    except Exception as ex:
        bundle.update(complete=False,blocked=type(ex).__name__)
    provisional(lib,out,recs)
    commitment=encode(bundle)
    save(out/'supervisor.json',commitment)
    print('Unattested candidate digests',sha(commitment),bundle.get('manifest_sha256','missing'),flush=True)
    print('Independent provenance and digest review required before verify.',flush=True)
    return outcome(recs)

def verify(lib,out,expected,anchor):
    v=lib[0]
    raw_receipt=(out/'supervisor.json').read_bytes()
    need(sha(raw_receipt)==expected,'supervisor digest')
    b=json.loads(raw_receipt,object_pairs_hook=v.unique)
    recs=b['records']
    try:
        need(b['complete'] is True and b['schema']==2 and b['manifest_sha256']==anchor and
             b['supervisor_sha256']==sha(Path(__file__).read_bytes()) and b['validator_sha256']==VALIDATOR and
             b['validator_profile_sha256']==VALIDATOR_PROFILE and
             b['source']==source_record() and b['diagnostic_only'] is True
             and b['selector_env']==dict(ENV,CARGO_INCREMENTAL='0'),'wrong provenance')
        setup_record=b['build']
        need(complete(setup_record) and setup_record['code']==0 and
             setup_record['end_ns']<=recs['adapter']['start_ns'] and
             0<setup_record['end_ns']-setup_record['start_ns']<=BUILD_TIMEOUT*10**9 and
             recs['pad_on']['end_ns']-setup_record['start_ns']<=COLLECTION_LIMIT*10**9,'build receipt')
        raw(out,'build','stderr',setup_record,64*MIB)
        original=build_message(raw(out,'build','stdout',setup_record,64*MIB),v)
        info=b['info']
        for k in ('core','adapter'):
            original[k].update(identity=info[k]['identity'],sha256=info[k]['sha256'])
        need(original==info,'build metadata differs from output')
        need(info['command']==lib[1].CARGO_TEST+['--lib','--bins','--test','gpu_choice','--no-run','--message-format=json']
             and info['core']['features']==[] and info['rust'].startswith('rustc 1.99.0 (b940084d7 ')
             and info['cargo'].startswith('cargo 1.99.0 '),'build identity')
        code,result=evaluate(lib,out,info,recs,anchor)
        print(json.dumps(result,sort_keys=True,default=str,allow_nan=False))
        return code
    except Exception as ex:
        print('Evidence rejected',type(ex).__name__,file=sys.stderr)
        return outcome(recs)

def main():
    deadline=now()+COLLECTION_LIMIT*10**9
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('action',choices=('collect','verify'))
    cli.add_argument('source',type=Path)
    cli.add_argument('validator_zip',type=Path)
    cli.add_argument('output',type=Path)
    cli.add_argument('--validator-profile',type=Path,required=True)
    cli.add_argument('--trusted-supervisor-sha256')
    cli.add_argument('--trusted-manifest-sha256')
    a=cli.parse_args()
    approved()
    profile=a.validator_profile.resolve(strict=True).read_bytes()
    check_profile(profile)
    root=a.source.resolve(strict=True)
    out=a.output.resolve()
    os.umask(0o077)
    archive=a.validator_zip.resolve(strict=True)
    separate(root,Path(__file__).resolve().parent,archive,out)
    source(root)
    lib=load_tools(root,archive)
    if a.action=='collect':
        need(not a.trusted_supervisor_sha256 and not a.trusted_manifest_sha256,'no predeclared fresh capture digests')
        return collect(lib,root,out,profile,deadline)
    need(a.trusted_supervisor_sha256 and a.trusted_manifest_sha256,'both independently trusted digests required')
    status=verify(lib,out,a.trusted_supervisor_sha256,a.trusted_manifest_sha256)
    # The internal status describes evidence and keeps the adapter contract. No aggregate-only green.
    return status if status else 2

if __name__=='__main__':
    try:sys.exit(main())
    except Exception as ex:
        print('Diagnostic HOLD',type(ex).__name__,file=sys.stderr)
        sys.exit(2)
