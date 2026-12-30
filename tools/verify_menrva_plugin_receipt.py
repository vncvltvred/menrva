#!/usr/bin/env python3
"""Read-only static receipt for Menrva's existing ProCraft/Craft plugin ABI.
No WASM execution, vendor sync, package rebuilding, downloads or filesystem writes.
This is not the host's full wasm/parser/permission/runtime qualification.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import tomllib
import zipfile

HEX=lambda b:hashlib.sha256(b).hexdigest()
BUNDLED=Path("crates/core/bundled-plugins")
MANIFESTS=("craft-extension.json","manifest.json")
SDK=Path("sdk/procraft-plugin")
HOST=Path("crates/craft-plugin-host")
HOST_PROVENANCE=Path("tools/provenance/craft-plugin-host")
HOST_FORK_RECEIPT="cbda9e494815b3f4b68c109c7d3b591813aa5d49b74b75fd46c02e88b999de9b"
BUNDLE_PROVENANCE=Path("tools/provenance/bundled-plugin-updates.json")
BUNDLED_UPDATES_SHA256="f5f0ada0cd77aac4d4a6c90efc6fc5d27200cc6505776d638a998f1a2d94b6e2"
CAP=900<<10
EXPECTED_RECEIPT="fe0576bddbc2f1015f9b438e3d92ebf1809d3fd11de1d1b73b839726ac885815"
VT={0x7f:"I32",0x7e:"I64",0x7d:"F32",0x7c:"F64"}

def digest(folder,vendor=False):
    paths=[]
    for here,dirs,names in os.walk(folder):
        dirs[:]=[d for d in dirs if d!="target" and not d.startswith(".")]
        for n in names:
            if not n.startswith(".") and (not vendor or n!="VENDORED"):
                paths.append(os.path.relpath(os.path.join(here,n),folder).replace(os.sep,"/"))
    h=hashlib.sha256()
    for p in sorted(paths):
        b=(folder/p).read_bytes()
        if vendor:b=b.replace(b"\r\n",b"\n")
        h.update(f"{p}\n{len(b)}\n".encode())
        h.update(b)
    return h.hexdigest()

def vendor_inventory(folder, originals=False):
    """Use the shared-crate digest's historical exclusions for vendor files.
    The detached originals inventory has no catch-all exclusions.
    """
    result={}
    for here,dirs,names in os.walk(folder):
        if not originals:
            dirs[:]=[d for d in dirs if d!="target" and not d.startswith(".")]
            names=[n for n in names if n!="VENDORED" and not n.startswith(".")]
        for d in dirs:
            assert not (Path(here)/d).is_symlink(),("linked vendor directory",d)
        for n in names:
            p=Path(here)/n
            assert p.is_file() and not p.is_symlink(),("nonregular vendor file",p)
            path=p.relative_to(folder).as_posix()
            result[path]=p.read_bytes()
    return result

def vendor_inventory_digest(inventory):
    # The original VENDORED digest has always normalized CRLF to LF.
    h=hashlib.sha256()
    for path,data in sorted(inventory.items()):
        data=data.replace(b"\r\n",b"\n")
        h.update(f"{path}\n{len(data)}\n".encode())
        h.update(data)
    return h.hexdigest()

def verify_host_fork(current, originals, note, receipt):
    """Verify the reviewed local bytes AND reconstruct the original vendor digest.
    No current bytes are silently ignored or normalized beyond the original digest
    contract. Exact approved changes include a checked upstream blob or an addition.
    """
    assert HEX(receipt)==HOST_FORK_RECEIPT,"unreviewed Menrva host receipt"
    header,*rows=receipt.decode("utf-8").splitlines()
    tag,app_ref,shared_ref,upstream_digest,fork_digest=header.split("\t")
    assert tag=="menrva-host-fork-v1"
    assert re.fullmatch(r"[0-9a-f]{40}",app_ref)
    assert note==["craft-plugins","craft-plugin-host",shared_ref,upstream_digest]
    reconstructed=dict(current)
    original=dict(originals)
    previous=""
    for row in rows:
        path,blob,upstream_sha,fork_sha,reason=row.split("\t")
        assert path>previous and reason
        assert "\\" not in path and ":" not in path and all(
            part not in ("","target","VENDORED") and not part.startswith(".")
            for part in path.split("/")
        ),("invalid vendor path",path)
        previous=path
        assert re.fullmatch(r"[0-9a-f]{64}",fork_sha) and path in current
        assert HEX(current[path])==fork_sha,("unreviewed local vendor bytes",path)
        if upstream_sha=="-":
            assert blob=="-" and path not in original,("invalid added vendor file",path)
            del reconstructed[path]
        else:
            assert re.fullmatch(r"[0-9a-f]{40}",blob) and re.fullmatch(r"[0-9a-f]{64}",upstream_sha)
            assert path in original,("missing original vendor bytes",path)
            data=original.pop(path)
            assert HEX(data)==upstream_sha and data!=current[path],("wrong original vendor bytes",path)
            git_blob=hashlib.sha1(f"blob {len(data)}\0".encode()+data).hexdigest()
            assert git_blob==blob,("wrong upstream Git blob",path)
            reconstructed[path]=data
    assert rows and not original,("unlisted vendor original",sorted(original))
    assert vendor_inventory_digest(reconstructed)==upstream_digest,"upstream vendor digest changed"
    assert vendor_inventory_digest(current)==fork_digest,"derived vendor digest changed"
    return upstream_digest,fork_digest

class Cursor:
    def __init__(self,b):self.b=b;self.i=0
    def byte(self):
        assert self.i<len(self.b),"short wasm"
        x=self.b[self.i];self.i+=1;return x
    def take(self,n):
        assert 0<=n<=len(self.b)-self.i,"short wasm section"
        r=self.b[self.i:self.i+n];self.i+=n;return r
    def u32(self):
        x=0
        for i in range(5):
            b=self.byte();x|=(b&127)<<(7*i)
            if b<128:
                assert x<=0xffffffff,"wasm u32 overflow"
                return x
        raise AssertionError("unterminated wasm u32")
    def name(self):return self.take(self.u32()).decode("utf-8")
    def vec(self,fn):
        n=self.u32();assert n<=len(self.b)-self.i,"invalid wasm vector"
        return [fn() for _ in range(n)]
    def ended(self):return self.i==len(self.b)

def surface(b):
    assert len(b)<=CAP and b[:8]==b"\0asm\1\0\0\0","module cap/header"
    c=Cursor(b[8:]);types=[];imports=[];funcs=[];exports={};memory=False;seen=set()
    while not c.ended():
        k=c.byte();s=Cursor(c.take(c.u32()))
        if k not in (1,2,3,7):continue
        assert k not in seen;seen.add(k)
        if k==1:
            def typ():
                assert s.byte()==0x60,"non-basic function type"
                return tuple(s.vec(lambda:VT[s.byte()])),tuple(s.vec(lambda:VT[s.byte()]))
            types=s.vec(typ)
        elif k==2:
            def imp():
                family,n=s.name(),s.name();assert s.byte()==0,"non-function import"
                idx=s.u32();return family,n,idx
            imports=s.vec(imp)
        elif k==3:funcs=s.vec(s.u32)
        elif k==7:
            def exp():
                return s.name(),s.byte(),s.u32()
            for name,kind,index in s.vec(exp):
                assert name not in exports,"duplicate wasm export"
                exports[name]=(kind,index)
        assert s.ended(),"trailing wasm section bytes"
    allfunc=[idx for _,_,idx in imports]+funcs
    imp=[(f,n,types[idx]) for f,n,idx in imports]
    mem=exports.get("memory",(None,None))[0]==2
    exp={n:types[allfunc[idx]] for n,(k,idx) in exports.items() if k==0}
    return imp,exp,mem

def signature(text):
    text=text.strip()
    if not text:return ()
    tokens=text.split(",")
    out=[]
    for token in tokens:
        t=token.strip().replace("ValType::","")
        if not t:continue
        if ";" in t:
            v,n=t.split(";");out.extend([v.strip()]*int(n.strip()))
        else:out.append(t)
    assert all(t in VT.values() for t in out),text
    return tuple(out)

def between(text,a,b):
    tail=text.split(a,1)[1];return tail.split(b,1)[0]

def abi_rules(root):
    commands=(root/"crates/core/src/plugin_commands.rs").read_text()
    run=(root/"crates/core/src/plugin_run.rs").read_text()
    host=(root/HOST/"src/abi.rs").read_text()
    permissions=dict(re.findall(r'"([^"]+)"\s*=>\s*Some\(PluginPermission::(\w+)\)',commands))
    # The exact current source tables, not guessed public method names.
    v1={}
    cmd=between(commands,"const COMMANDS:","];")
    for n,p,ps,rs in re.findall(r'\("([^"]+)",\s*PluginPermission::(\w+),\s*&\[([^\]]*)\],\s*&\[([^\]]*)\]\)',cmd):
        v1[n]=(p,(signature(ps),signature(rs)))
    assert len(v1)==cmd.count("PluginPermission::")
    utils=between(commands,"const UTILITIES:","];")
    util=re.findall(r'\("([^"]+)",\s*&\[([^\]]*)\],\s*&\[([^\]]*)\]\)',utils)
    assert util
    for n,ps,rs in util:v1[n]=(None,(signature(ps),signature(rs)))
    spec=between(host,"pub const IMPORTS_1:","];")
    v2={n:(signature(ps),signature(rs)) for n,ps,rs in re.findall(r'\("([^"]+)",\s*&\[([^\]]*)\],\s*&\[([^\]]*)\]\)',spec)}
    assert len(v2)>=10
    constants=dict(re.findall(r'const (\w+): &str = "(procraft_[^"]+)";',run))
    hook_names=dict(re.findall(r'"([^"]+)"\s*=>\s*Some\(Hook::(\w+)\)',run))
    fits=between(run,"fn fits(self, module: &Module, family: &str) -> bool {","/// Two numbers")
    arms=list(re.finditer(r'(Hook::\w+(?:\s*\|\s*Hook::\w+)*)\s*=>',fits))
    req={}
    for i,m in enumerate(arms):
        body=fits[m.end():arms[i+1].start() if i+1<len(arms) else len(fits)]
        ex={constants[n]:(signature(ps),signature(rs)) for n,ps,rs in re.findall(r'exports\(\s*module,\s*&named\(family,\s*(\w+)\),\s*&\[([^\]]*)\],\s*&\[([^\]]*)\]\s*\)',body)}
        for hook in re.findall(r"Hook::(\w+)",m[1]):req[hook]=(ex,"has_memory(module)" in body)
    assert all(req[h][0] for h in hook_names.values())
    return permissions,v1,v2,hook_names,req

def check_abi(j,kind,imp,exp,mem,rules):
    permissions,v1,v2,hook_names,req=rules
    def ex(name,ps,rs):
        assert exp.get(name)==(tuple(ps),tuple(rs)),f"wrong/missing export {name}"
    if kind=="v1":
        granted={permissions[p] for p in j.get("permissions",[])}
        for fam,n,sig in imp:
            assert fam=="procraft",("old v1 import family",fam)
            perm,typ=v1[n]
            assert sig==typ and (perm is None or perm in granted),("v1 signature/permission",n)
        hooks=[hook_names[h] for h in j.get("hooks",[])]
        if j.get("layer_kinds"):hooks.append("Layers")
        if j.get("brush_engines"):hooks.append("Brushes")
        for h in hooks:
            required,needmem=req[h]
            for n,(ps,rs) in required.items():ex(n,ps,rs)
            assert mem or not needmem,h
        if any(c.get("kind")!="feature" for c in j.get("controls",[])):ex("procraft_control",["I32","F32"],[])
        if j.get("actions"):ex("procraft_action",["I32"],["I32"])
        if "panel" in j.get("permissions",[]):ex("procraft_panel_event",["I32","F32"],["I32"])
        assert not j.get("kinds"),"custom canvas needs explicit verification"
        return "procraft"
    families={"craft","procraft","tooncraft"}
    imported={f.removesuffix("@1") for f,_,_ in imp}
    assert len(imported)<=1
    for f,n,sig in imp:
        assert f.endswith("@1") and f.removesuffix("@1") in families and v2[n]==sig,("v2 import signature/family",f,n)
    candidates=[f for f in families if (not imported or f in imported) and all(
        exp.get(f+"_"+n)==sig for n,sig in
        (("alloc",(("I32",),("I32",))),("start",((),("I32",))),("message",(("I32","I32"),("I32",)))))]
    assert len(candidates)==1 and mem,"v2 family/memory/entry exports"
    f=candidates[0]
    if f+"_stop" in exp:ex(f+"_stop",[],[])
    apps=j.get("apps",{})
    assert ("procraft" in apps if apps else f in {"procraft","craft"}),"legacy app id admission"
    assert j["api"]==1
    return f+"@1"

def bundle_receipt_digest(rows):
    return HEX(json.dumps(rows,separators=(",",":")).encode())

def verify_bundled_fork(rows, archive_blobs, receipt):
    """Verify the exact local update rows and reverse only those reviewed rows
    against the retained frozen baseline. No weakening of live source/ABI checks.
    """
    assert HEX(receipt)==BUNDLED_UPDATES_SHA256,"unreviewed bundled plugin updates"
    doc=json.loads(receipt)
    assert doc["schema"]=="menrva-bundled-receipt-v1"
    assert doc["frozen_receipt"]==EXPECTED_RECEIPT
    assert re.fullmatch(r"[0-9a-f]{40}",doc["public_upstream_commit"])
    reconstructed=[list(row) for row in rows]
    positions={row[0]:i for i,row in enumerate(rows)}
    assert len(positions)==len(rows)==15
    assert set(archive_blobs)==set(positions)
    seen=set()
    for update in doc["updates"]:
        name=update["name"]
        assert name not in seen and name in positions and update["reason"]
        seen.add(name)
        index=positions[name]
        old,new=update["prior"],update["derived"]
        assert len(old)==len(new)==9 and old[0]==new[0]==name
        assert old[:3]==new[:3] and old[4]==new[4] and old[8]==new[8],("ABI changed",name)
        assert tuple(map(int,old[3].split("."))) < tuple(map(int,new[3].split("."))),("version not newer",name)
        assert re.fullmatch(r"[0-9a-f]{40}",update["upstream_git_blob"])
        assert re.fullmatch(r"[0-9a-f]{40}",update["menrva_commit"])
        assert archive_blobs[name]==update["menrva_git_blob"],("unreviewed bundle blob",name)
        assert rows[index]==new,("unreviewed derived bundle receipt",name)
        reconstructed[index]=old
    assert seen=={"storage-folder","vector-layers"}
    assert bundle_receipt_digest(reconstructed)==EXPECTED_RECEIPT,"historical bundle receipt changed"
    current=bundle_receipt_digest(rows)
    assert current==doc["derived_receipt"],"derived bundle receipt changed"
    return current

def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--repo",type=Path,default=Path.cwd())
    ap.add_argument("--expect-receipt",default=EXPECTED_RECEIPT,help="historical frozen receipt by default; optionally assert the exact reviewed derived receipt too")
    args=ap.parse_args();r=args.repo.resolve()
    assert re.search(r'App::new\(\s*"procraft"\s*,', (r/"crates/core/src/plugin_v2.rs").read_text()),"old app id lost"
    assert 'raw.compat.procraft' in (r/"crates/core/src/plugin_file.rs").read_text(),"old v1 compat key lost"
    assert 'const FROM: &str = "procraft";' in (r/"crates/core/src/plugin_commands.rs").read_text(),"old v1 import family lost"
    p=r/SDK;expected=(p/"VENDORED").read_text().split()[3];actual=digest(p,True)
    assert actual==expected,(SDK,"vendor mismatch",actual,expected)
    print("VENDOR",SDK,actual)
    p=r/HOST;provenance=r/HOST_PROVENANCE
    upstream,fork=verify_host_fork(
        vendor_inventory(p),vendor_inventory(provenance/"upstream",originals=True),
        (p/"VENDORED").read_text().split(),(provenance/"fork.tsv").read_bytes(),
    )
    print("VENDOR",HOST,"upstream",upstream,"reviewed Menrva fork",fork)
    rules=abi_rules(r)
    bundle=r/BUNDLED
    sources=dict(line.split() for line in (bundle/"sources.txt").read_text().splitlines())
    paths=sorted(p for p in bundle.iterdir() if p.suffix in {".craft-plugin",".procraft-plugin"})
    assert len(paths)==len(sources)==15
    ids=set();counts={"v1":0,"v2":0};receipt=[];archive_blobs={}
    for p in paths:
        folder=r/"plugins"/p.name.rsplit(".",1)[0]
        data=p.read_bytes()
        archive_blobs[folder.name]=hashlib.sha1(f"blob {len(data)}\0".encode()+data).hexdigest()
        with zipfile.ZipFile(p) as z:
            names=z.namelist();assert len(set(names))==len(names) and z.testzip() is None
            assert all(not n.startswith("/") and ".." not in n.split("/") and "\\" not in n for n in names)
            manifests=[n for n in MANIFESTS if n in names];assert len(manifests)==1
            manifest=manifests[0];kind="v1" if manifest==MANIFESTS[0] else "v2"
            counts[kind]+=1
            j=json.loads(z.read(manifest));s=json.loads((folder/manifest).read_text())
            locales=s.pop("locales",None)
            assert (json.loads(z.read("assets/procraft-locales.json")) if "assets/procraft-locales.json" in names else None)==locales
            packed=dict(j)
            if kind=="v1":
                assert j["schema"]==1 and "procraft" in j["compat"]
                version_cap=int(re.search(r"pub\(crate\) const INTERFACE: u32 = (\d+);",(r/"crates/core/src/plugin_file.rs").read_text())[1])
                assert 1<=j["compat"]["procraft"]["interface"]<=version_cap
                files=packed.pop("files")
                assert set(names)=={manifest}|{f["path"] for f in files}
                for f in files:
                    b=z.read(f["path"])
                    assert f["sha256"]==HEX(b) and f["size"]==len(b)
            assert packed==s,(folder,"source manifest differs")
            assert j["id"] not in ids;ids.add(j["id"])
            for n in names:
                # Real source payloads (filters, assets, brushes, readmes,
                # licenses). The generated manifest/locales and WASM are
                # checked by their respective owners.
                if n in (manifest,"plugin.wasm","assets/procraft-locales.json"):continue
                assert (folder/n).is_file() and z.read(n)==(folder/n).read_bytes(),(folder,n)
            wasm=z.read("plugin.wasm")
            imp,exp,mem=surface(wasm)
            family=check_abi(j,kind,imp,exp,mem,rules)
            abi=HEX(json.dumps([sorted(imp),sorted(exp.items()),mem],separators=(",",":")).encode())
            packed_digest=HEX(data);wasm_digest=HEX(wasm)
        parts=[digest(folder)]
        if kind=="v2":parts.append(digest(r/SDK))
        if 'path = "../kit"' in (folder/"Cargo.toml").read_text():parts.append(digest(r/"plugins/kit"))
        source=parts[0] if len(parts)==1 else HEX("".join(parts).encode())
        assert sources[folder.name]==source,(folder,"source receipt")
        receipt.append([folder.name,kind,j["id"],j["version"],family,source,packed_digest,wasm_digest,abi])
        print(f"{folder.name}: {kind} {family} {j['id']} v{j['version']} | src {source} | zip {packed_digest} | wasm {wasm_digest} | ABI {abi}")
    assert counts=={"v1":6,"v2":9}
    canonical=verify_bundled_fork(receipt,archive_blobs,(r/BUNDLE_PROVENANCE).read_bytes())
    for path in ("sdk/template","sdk/examples/hello-panel"):
        cargo=tomllib.loads((r/path/"Cargo.toml").read_text())
        lock=tomllib.loads((r/path/"Cargo.lock").read_text())
        dep=cargo["dependencies"].get("menrva-plugin") or cargo["dependencies"].get("procraft-plugin")
        assert dep and dep.get("package","procraft-plugin")=="procraft-plugin"
        assert any(j["name"]=="procraft-plugin" and j["version"]=="0.1.0" for j in lock["package"])
        print("SDK package identity",path,"source alias",next(iter(cargo["dependencies"])),"locked procraft-plugin 0.1.0")
    if args.expect_receipt!=EXPECTED_RECEIPT:
        assert canonical==args.expect_receipt,("bundle receipt changed",canonical,args.expect_receipt)
    print("STATIC PLUGIN COMPAT RECEIPT",len(receipt),"bundles",counts,"frozen",EXPECTED_RECEIPT,"reviewed Menrva",canonical)
    print("No WASM was executed; native host and frozen compatibility tests are still required.")
    return receipt,archive_blobs
if __name__=="__main__":main()
