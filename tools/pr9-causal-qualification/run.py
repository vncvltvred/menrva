"""One isolated hosted ABBA diagnostic, exact original transform assertions.
No release/timing qualification or native completion inference. No remote writes.
Only runner-owned fresh worktree, evidence, cargo and target are modified.
"""
from pathlib import Path
from collections import deque
import ast, hashlib, json, os, re, shutil, signal, stat, subprocess, sys, time

S='3c2950dd464a3497a5c9c385e964133acc8be215'; S_TREE='7c73059bdf88cd913acec80da4b38644b8024e8d'
BASE_TREE='efe19c97bca3654b20690ab0526b95b0052fb202'; FULL_TREE='f9b0f8696b2be9b860dc8d176cf03a1b1626ad13'; PROJECTED_TREE='88ae1d2c66c2ac0331215b73dd28e0b1a71b9d92'
LOCK='0cd31fb03eb6cb5e04e6335fd807d20949853b68'; FULL_PATHS_SHA='a930e8ec554292e27079a6ad01e3a5e0bdb57922a2dfdde99ad9c2afa9f2a8a4'; PROJECTED_PATHS_SHA='01181dea168fc44d009f4ea42078a96410c56ee55ca96d74d9b2f7925a48f4d5'
SELECTED='touch_gpu_tests::a_transform_begun_as_the_frames_still_lay_a_stroke_waits_for_them'; SHORT=SELECTED.rsplit('::',1)[1].encode(); TEST_PATH='crates/core/src/touch_gpu_tests.rs'
BEFORE_SELECTED_SHA='2985cb355c3dbb4de7d889c80e7980aad1823c1251a52c38a4f46cb6690df066'; SELECTED_SHA='bbad9dd73ad0ebeb68c573cb95436392fbfe809e27453bea13e1d8e045d2ec88'
PATCHES=(('transport.patch','3fbf8aaeba02a2c55f9a8598835736cd178c3f449c13ea156dff06e2cd16d43e',41),('core-v2.patch','ea43176a211f45029897afb6b5d026e9a6d52f7613cae85948d57adf5e9ef075',5),('gpu-v2.patch','291a73d069205b2c841423e0cbde036b6f78d1e171456bb6c785ffb84825f9b4',7),('clock-bridge.patch','5786aee5fb4319ba38691320ecb9375ad0102aed5846aeb87feed07a9521ca69',1))
TRANSPORT_SCOPE={'crates/core/Cargo.toml': 'M', 'crates/core/src/clipboard.rs': 'M', 'crates/core/src/crop.rs': 'M', 'crates/core/src/crop_edit.rs': 'M', 'crates/core/src/editor_steps.rs': 'M', 'crates/core/src/export_run.rs': 'M', 'crates/core/src/faulted_editor_tests.rs': 'A', 'crates/core/src/frame.rs': 'M', 'crates/core/src/frame_loop.rs': 'M', 'crates/core/src/held_pen.rs': 'M', 'crates/core/src/layers.rs': 'M', 'crates/core/src/lib.rs': 'M', 'crates/core/src/lost.rs': 'M', 'crates/core/src/owner_turn.rs': 'A', 'crates/core/src/pending_stroke.rs': 'A', 'crates/core/src/pick.rs': 'M', 'crates/core/src/plugin_artwork.rs': 'M', 'crates/core/src/pour.rs': 'M', 'crates/core/src/project.rs': 'M', 'crates/core/src/project/openraster.rs': 'M', 'crates/core/src/recolor.rs': 'M', 'crates/core/src/scene3d.rs': 'M', 'crates/core/src/selection.rs': 'M', 'crates/core/src/state_access.rs': 'A', 'crates/core/src/text.rs': 'M', 'crates/core/src/touch.rs': 'M', 'crates/core/src/touch/mail.rs': 'M', 'crates/core/src/touch/pen.rs': 'M', 'crates/core/src/touch_gpu_tests.rs': 'M', 'crates/core/src/transform.rs': 'M', 'crates/gpu/Cargo.toml': 'M', 'crates/gpu/src/canvas.rs': 'M', 'crates/gpu/src/canvas/carry_check.rs': 'M', 'crates/gpu/src/canvas/dry_dual_resident.rs': 'A', 'crates/gpu/src/canvas/rewind.rs': 'M', 'crates/gpu/src/canvas/smudge.rs': 'M', 'crates/gpu/src/lib.rs': 'M', 'crates/gpu/src/pass_times.rs': 'M', 'crates/gpu/src/placed.rs': 'M', 'crates/gpu/src/sent.rs': 'M', 'crates/gpu/src/stale.rs': 'M'}
FEATURE='dry-rule-supersedence-observer'; FEATURES=['dry-dual-resident','dry-rule-pair-native','dry-rule-pair-observer',FEATURE]
CONFIG=('profile.test.package.menrva-gpu.debug=0','profile.test.package.menrva-core.debug=0','profile.test.package.menrva-core.strip="debuginfo"')
RUNTIME={'MENRVA_STROKE_DRAIN_CAPTURE':'1','MENRVA_DRY_RULE_SUPERSEDENCE_CAPTURE':'1','MENRVA_DRY_DUAL_RESIDENT_CAPTURE':'resident','MENRVA_DRY_RULE_PAIR_OBSERVE':'1'}; MODE='MENRVA_DRY_RULE_PAIR_NATIVE_CAPTURE'; ARMS=(('A1','baseline'),('B1','paired'),('B2','paired'),('A2','baseline'))
RAW=re.compile(rb'(?m)^[ \t]*#\[test\][ \t]*\r?$'); DIRECT=re.compile(rb'(?m)^([ \t]*)(#\[test\])([ \t]*\r?\n)((?:(?:[ \t]*#\[[^\r\n]*\][ \t]*\r?\n)|(?:[ \t]*//[^\r\n]*\r?\n))*)[ \t]*(?:pub(?:\([^\r\n]*\))?[ \t]+)?fn[ \t]+([A-Za-z_][A-Za-z_0-9]*)[ \t]*\(')
OLD=b'#[test]'; NEW=b'#[allow(dead_code)]'; MIB=1<<20; START=8192; WARN=4400; HARD=4096
DRY_FIELDS=('resident','eligible_strokes','selected_strokes','ineligible_strokes','terminal_commits','terminal_windows','attempted_windows','resident_windows','windowed_windows','resident_dispatches','windowed_dispatches','resident_synthesis_dispatches','windowed_synthesis_dispatches','faults','renderer_omission','capture_valid','resident_growths','max_resident_plane_bytes','max_resident_storage_bytes','texture_to_buffer_calls','buffer_to_texture_calls','texture_to_texture_calls','copy_payload_bytes','window_submits')
PAIR_FIELDS=('owned_scopes','returned_scopes','considered','rejected_shape','rejected_next','rejected_timestamp','timestamp_absent','timestamp_exhausted','rejected_owner','rejected_rule','single_rule','rejected_before_synth','rejected_mark_tip','rejected_window','eligible','eligible_scopes','max_pairs_in_scope','invalid','capture_valid')
NATIVE_FIELDS=('paired','capture_valid','deferred_rules','accepted_rules','recorded_rules','rule_passes','synth_passes','synth_dispatches','pairs','ordinary_fallbacks','faults')
SUPER_FIELDS=('owned_scopes','returned_scopes','render_pieces','actual_old_pairs','lower_attested','source_rejected','no_previous','nonconsecutive','cut_changed','identity_changed','exact_equal_inputs','equal_rect_only','contained_rect_only','noncontained','exact_equal_max_run','exact_equal_previous_area','containment_previous_area','exact_equal_clock_barrier','exact_equal_clock_free','invalid','capture_valid')
class Hold(RuntimeError): pass
def require(x,msg):
    if not x: raise Hold(msg)
def digest(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def sha(b):return hashlib.sha256(b).hexdigest()
def oid(b):return hashlib.sha1(f'blob {len(b)}\0'.encode()+b).hexdigest()
def git(src,*args):
    return subprocess.check_output(['git','-C',str(src),*args],env={'PATH':'/usr/bin:/bin','GIT_CONFIG_NOSYSTEM':'1','GIT_CONFIG_GLOBAL':'/dev/null','GIT_TERMINAL_PROMPT':'0','GIT_NO_LAZY_FETCH':'1'},timeout=120)
def tree(src):return git(src,'write-tree').decode().strip()
def inventory(src,ref):
    out={}
    for row in git(src,'ls-tree','-r','-z',ref).split(b'\0'):
        if not row:continue
        meta,path=row.split(b'\t',1);mode,kind,obj=meta.decode().split();name=path.decode();require(mode in ('100644','100755') and kind=='blob' and name not in out and all(x not in ('','.','..') for x in name.split('/')),'unexpected tracked source inventory');out[name]=(mode,obj)
    return out
def selected_span(data):
    hits=[x for x in DIRECT.finditer(data) if x[5]==SHORT];require(len(hits)==1,'original exact selector missing or duplicate');h=hits[0]
    close=re.search(rb'(?m)^'+re.escape(h[1])+rb'}[ \t]*\r?$',data[h.end():]);require(close is not None,'original exact body close absent');return data[h.start():h.end()+close.end()]
def raw_manifest(src,ref,expected_len,expected_digest=None,repair_crlf=False):
    inv=inventory(src,ref);require(len(inv)==expected_len,'wrong exact tracked source count');h=hashlib.sha256();rows=[]
    for name,(mode,obj) in sorted(inv.items()):
        p=src/name;require(p.is_file() and not p.is_symlink() and p.resolve().is_relative_to(src) and bool(p.stat().st_mode&0o111)==(mode=='100755'),'wrong actual source regular mode '+name);data=p.read_bytes()
        # The repo's existing CRLF BAT attribute is the only known checkout
        # transformation. Materialize exact underlying tracked blob, not a new edit.
        if repair_crlf and name=='android/gradlew.bat' and oid(data)!=obj:
            raw=git(src,'cat-file','blob',obj);require(obj=='db3a6ac207e507b0bc1635a9f2c18d3b174e682e' and data.replace(b'\r\n',b'\n')==raw,'unexpected CRLF checkout change');p.write_bytes(raw);data=raw
        require(oid(data)==obj,'raw worktree differs exact Git blob '+name);row=f'{mode} {obj} {sha(data)} {len(data)} {name}\n';h.update(row.encode());rows.append(row)
    require(expected_digest is None or h.hexdigest()==expected_digest,'all-path source SHA256 digest mismatch');return inv,h.hexdigest(),''.join(rows)
def apply(src,patch):
    # Exact forward/reverse/reapply with no three-way/fuzzy edit or network.
    previous=tree(src);git(src,'apply','--check','--index','--whitespace=error-all',str(patch));git(src,'apply','--index','--whitespace=error-all',str(patch));after=tree(src)
    git(src,'apply','--reverse','--check','--index','--whitespace=error-all',str(patch));git(src,'apply','--reverse','--index','--whitespace=error-all',str(patch));require(tree(src)==previous,'strict patch inverse tree mismatch')
    git(src,'apply','--index','--whitespace=error-all',str(patch));require(tree(src)==after,'strict patch replay tree mismatch');return after
def materialize(src,wrapper,evidence):
    require(git(src,'rev-parse','HEAD').decode().strip()==S and tree(src)==S_TREE and not git(src,'status','--porcelain','--untracked-files=all'),'wrong pristine remote S source')
    raw_manifest(src,S_TREE,3094,repair_crlf=True);pdir=wrapper/'tools/pr9-causal-qualification';patch_receipts=[]
    for name,wanted,paths in PATCHES:
        p=pdir/name;require(digest(p)==wanted,'wrong exact reviewed patch '+name);data=p.read_bytes();scope=re.findall(rb'(?m)^diff --git a/(\S+) b/(\S+)$',data)
        require(len(scope)==paths and len(set(scope))==paths and all(x==y and x.startswith((b'crates/core/',b'crates/gpu/')) for x,y in scope),'transport includes unexpected path')
        if name=='transport.patch':
            require({x.decode() for x,_ in scope}==set(TRANSPORT_SCOPE) and data.count(b'\nnew file mode 100644\n')==5,'exact transport scope/modes expected 5 additions +36 modifications')
            before=inventory(src,S_TREE)
            require(all((path not in before if kind=='A' else before.get(path,('',''))[0]=='100644') for path,kind in TRANSPORT_SCOPE.items()),'exact transport original mode/status mismatch')
        after=apply(src,p);patch_receipts.append({'path':name,'sha256':wanted,'changed_paths':len(scope),'tree':after})
        if name=='transport.patch':
            require(after==BASE_TREE,'transport does not derive exact local d8215fcc tree');after_inv=inventory(src,BASE_TREE);require(len(after_inv)==3099 and all(after_inv[path][0]=='100644' for path in TRANSPORT_SCOPE),'exact transport post modes');require(sha(selected_span((src/TEST_PATH).read_bytes()))==BEFORE_SELECTED_SHA,'pre-observer exact original body mismatch')
    require(tree(src)==FULL_TREE and git(src,'hash-object','--no-filters','Cargo.lock').decode().strip()==LOCK,'wrong exact diagnostic overlay tree or unchanged lock')
    inv,h,rows=raw_manifest(src,FULL_TREE,3099,FULL_PATHS_SHA);(evidence/'full-source-inventory.txt').write_text(rows);changed=[];counts=[0,0,0];found=0
    for name in sorted(inv):
        if not (name.startswith('crates/core/src/') and name.endswith('.rs')):continue
        p=src/name;data=p.read_bytes();hits=list(DIRECT.finditer(data));counts[0]+=len(RAW.findall(data));counts[1]+=len(hits);cuts=[]
        for hit in hits:
            if hit[5]==SHORT:
                found+=1;require(name==TEST_PATH and sha(selected_span(data))==SELECTED_SHA and len(selected_span(data))==5435,'wrong original exact diagnostic-only selected span')
            else:cuts.append(hit.start(2))
        if not cuts:continue
        out=data
        for x in reversed(cuts):require(out[x:x+len(OLD)]==OLD,'wrong registration byte preimage');out=out[:x]+NEW+out[x+len(OLD):]
        restored=out
        for j,x in reversed(list(enumerate(cuts))):
            y=x+j*(len(NEW)-len(OLD));require(restored[y:y+len(NEW)]==NEW,'wrong registration inverse');restored=restored[:y]+OLD+restored[y+len(NEW):]
        require(restored==data,'registration inverse not exact');counts[2]+=len(cuts);changed.append(name);p.write_bytes(out)
    require(counts==[3969,3927,3926] and len(changed)==374 and found==1,'wrong exact reviewed registration projection counts')
    git(src,'add','--',*changed);require(tree(src)==PROJECTED_TREE,'wrong exact reviewed projected Git tree')
    inv2,h2,rows2=raw_manifest(src,PROJECTED_TREE,3099,PROJECTED_PATHS_SHA);(evidence/'projected-source-inventory.txt').write_text(rows2)
    require(set(inv)==set(inv2) and sha(selected_span((src/TEST_PATH).read_bytes()))==SELECTED_SHA,'unchanged selected source required')
    return {'patches':patch_receipts,'full_tree':FULL_TREE,'projected_tree':PROJECTED_TREE,'full_paths_sha256':h,'projected_paths_sha256':h2,'source_blob_count':len(inv2),'projection_counts':counts,'projection_files':len(changed),'selected_sha256':SELECTED_SHA,'selected_bytes':5435,'lock_blob':LOCK}
def parse_fields(s,fields,bools):
    d={}
    for item in s.split(', '):
        m=re.fullmatch(r'([a-z_]+): (true|false|\d+)',item)
        if not m or m[1] in d:return None
        k,x=m.groups();d[k]=x=='true' if x in ('true','false') else int(x)
    if tuple(d)!=fields or any(type(d[k]) is not bool for k in bools) or any(type(d[k]) is not int or not 0<=d[k]<(1<<64) for k in fields if k not in bools):return None
    return d
def chrono_boundaries(rows,h):
    """Conservative diagnostic linkage only. Never equate presentation with
    scanout, observed owner return with a physical driver time, or omitted
    rows with no activity. Rows are captured on multiple threads, so only
    same-thread order and actual interval timestamps are used for joins.
    """
    terminals={'barrier-admitted','barrier-deadline-no-guard','barrier-deadline-resident','barrier-stop-fault','barrier-lost-gpu','barrier-resident-reducer-refused','barrier-resident-reducer-fault'}
    kinds=[];parsed=[];bad=False
    def opt(x):return None if x=='None' else int(x[5:-1])
    for idx,line in enumerate(rows):
        if m:=re.fullmatch(r'STROKE_DRAIN_V2 us=(-?\d+) kind=(foreign-cut|actual-wake) barrier=(\d+) .*',line):
            item={'index':idx,'us':int(m[1]),'kind':m[2],'barrier':int(m[3]),'thread':None,'gen':None,'related':None,'canvas':None,'frames':None,'details':''}
        else:
            m=re.fullmatch(r'STROKE_DRAIN_V2 us=(-?\d+) kind=([a-z-]+) thread=ThreadId\((\d+)\) barrier=(None|Some\(\d+\)) generation=(None|Some\(\d+\)) related_us=(None|Some\(-?\d+\)) owner_in_flight_now=(true|false) work_cumulative=\(\d+, \d+, \d+\) details=(.*?) resident_snapshot=(.*)',line)
            if not m:bad=True;continue
            canv=re.search(r'canvas_id_ended_cumulative_stamps_work_lists_pixels_windows_unshown_flags=Some\(\((\d+),',m[9]);frame=re.match(r'Some\("frames=(\d+) ',m[9]);item={'index':idx,'us':int(m[1]),'kind':m[2],'thread':int(m[3]),'barrier':opt(m[4]),'gen':opt(m[5]),'related':opt(m[6]),'canvas':int(canv[1]) if canv else None,'frames':int(frame[1]) if frame else None,'details':m[8],'snapshot':m[9]}
        kinds.append(item['kind']);parsed.append(item)
    by=lambda kind:[r for r in parsed if r['kind']==kind]
    canvas_ids={r['canvas'] for r in parsed if r['canvas'] is not None};gens={r['gen'] for r in parsed if r['kind'].startswith('frame-') and r['gen'] is not None}
    rows_ok=bool(h and int(h[1])==3000000 and 0<int(h[2])==len(rows)<=512 and int(h[3])==int(h[4])==0 and h[7]=='true' and not bad and len(parsed)==len(rows))
    begin=by('tool-begin');result=by('tool-begin-result');end=by('tool-end-entry')
    minimum=bool(rows_ok and len(begin)==len(result)==len(end)==1 and begin[0]['thread']==result[0]['thread']==end[0]['thread'] and begin[0]['related']==0 and begin[0]['barrier'] is None and result[0]['barrier'] is None and end[0]['barrier'] is None and begin[0]['index']<result[0]['index']<end[0]['index'] and begin[0]['us']<=result[0]['us']<=end[0]['us'] and result[0]['details'] in ('some=true','some=false') and end[0]['details']=='commit=true' and end[0]['related'] is not None and end[0]['related']>0 and len(gens)==1)
    order_ok=False;begin_ok=False;end_ok=False;begin_entries=[];end_entries=[];pairs=[];joined=[];absence=None
    if minimum:
        thread=begin[0]['thread'];end_start=end[0]['related'];tool_result=result[0]['details']=='some=true'
        entries=by('barrier-entry');exits=[r for r in parsed if r['kind'] in terminals]
        ids=[r['barrier'] for r in entries]
        order_ok=bool(entries and len(entries)==len(exits) and all(r['thread']==thread and r['barrier'] is not None for r in entries+exits) and len(set(ids))==len(ids) and ids==sorted(ids))
        if order_ok:
            for i,entry in enumerate(entries):
                matches=[r for r in exits if r['barrier']==entry['barrier']]
                after=entries[i+1]['index'] if i+1<len(entries) else len(rows)
                if len(matches)!=1:order_ok=False;break
                terminal=matches[0]
                if not (entry['index']<terminal['index']<after and entry['us']<=terminal['us'] and entry['related']==terminal['related'] and entry['related'] in (0,end_start)):
                    order_ok=False;break
                interval={'id':entry['barrier'],'entry_index':entry['index'],'terminal_index':terminal['index'],'entry_us':entry['us'],'terminal_us':terminal['us'],'related_us':entry['related'],'initial_guard':entry['details'],'terminal_kind':terminal['kind']};pairs.append(interval)
            if order_ok:
                # Cut/wake/first-resident observations must belong to a real
                # matched live barrier; no unmatched barrier receipt credited.
                for r in parsed:
                    if r['kind'] not in ('foreign-cut','actual-wake','barrier-first-resident'):continue
                    if not any(x['id']==r['barrier'] and x['entry_index']<r['index']<x['terminal_index'] for x in pairs):order_ok=False;break
        if order_ok:
            begin_entries=[x for x in pairs if x['related_us']==0];end_entries=[x for x in pairs if x['related_us']==end_start];finished=by('tool-finished');settled=by('tool-settled');flushed=by('tool-real-flush-returned')
            position_ok=bool(begin_entries and len(end_entries)==1 and all(begin[0]['index']<x['entry_index']<x['terminal_index']<result[0]['index'] and begin[0]['us']<=x['entry_us']<=x['terminal_us']<=result[0]['us'] for x in begin_entries) and end[0]['index']<end_entries[0]['entry_index']<end_entries[0]['terminal_index'] and end[0]['us']<=end_entries[0]['entry_us'] and [x['id'] for x in pairs]==[x['id'] for x in begin_entries+end_entries])
            if position_ok:
                first=begin_entries[0];second=begin_entries[1] if len(begin_entries)==2 else None
                if len(begin_entries)==1 and first['initial_guard']=='initial_guard=false' and first['terminal_kind']!='barrier-admitted' and not tool_result and not finished and not settled and not flushed:
                    begin_ok=True;absence='second_begin_barrier_not_entered_after_actual_first_terminal_refusal'
                elif second and first['initial_guard']=='initial_guard=false' and second['initial_guard']=='initial_guard=true' and first['terminal_kind']=='barrier-admitted' and len(finished)==len(settled)==1:
                    f,t=finished[0],settled[0];between=(f['thread']==t['thread']==thread and f['related']==t['related']==0 and first['terminal_index']<f['index']<t['index']<second['entry_index'] and first['terminal_us']<=f['us']<=t['us']<=second['entry_us'])
                    if between and second['terminal_kind']!='barrier-admitted' and not tool_result and not flushed:begin_ok=True
                    elif between and second['terminal_kind']=='barrier-admitted' and tool_result and len(flushed)==1:
                        f=flushed[0];begin_ok=(f['thread']==thread and f['related']==0 and second['terminal_index']<f['index']<result[0]['index'] and second['terminal_us']<=f['us']<=result[0]['us'])
                er=end_entries[0];admitted=by('tool-end-admitted')
                if er['initial_guard']=='initial_guard=false':
                    if er['terminal_kind']!='barrier-admitted' and not admitted:end_ok=True
                    elif er['terminal_kind']=='barrier-admitted' and len(admitted)==1:
                        x=admitted[0];end_ok=bool(x['thread']==thread and x['related']==end_start and er['terminal_index']<x['index'] and er['terminal_us']<=x['us'] and x['details']==('open=true' if tool_result else 'open=false'))
    # The presentation hook runs only after present_if_current accepted the
    # same registered generation. Require a real completed owner return and
    # the following finished and accepted presented events on that same
    # generation+thread and real resident canvas. State::finish_frame calls
    # showed() once when a flat canvas is drawn and not busy, incrementing
    # frames by one. Equal counts mean this join was not counted, not that
    # physical display scanout happened (or that a particular busy reason held).
    groups={}
    for r in parsed:
        if r['kind'].startswith('frame-') and r['gen'] is not None and r['thread'] is not None:groups.setdefault((r['thread'],r['gen']),[]).append(r)
    for (thread,gen),frame_rows in groups.items():
        for a,b,c in zip(frame_rows,frame_rows[1:],frame_rows[2:]):
            if [a['kind'],b['kind'],c['kind']]!=['frame-owner-return','frame-finished','frame-presented']:continue
            if not re.fullmatch(r'status=Completed actual_unlocked_us=\d+ actual_waited_us=\d+',a['details']):continue
            if not (a['canvas'] is not None and a['canvas']==b['canvas'] and a['frames'] is not None and b['frames'] is not None and b['frames']-a['frames'] in (0,1) and a['related'] is not None and a['related']<=a['us']<=b['us']<=c['us'] and c.get('snapshot')=='None' and c['details']==''):continue
            # Require real owner interval intersection with a matched begin
            # barrier, not an unrelated frame observed after tool completion.
            crosses=[x['id'] for x in begin_entries if max(a['related'],x['entry_us'])<min(a['us'],x['terminal_us'])]
            if crosses:joined.append({'thread':thread,'generation':gen,'canvas':a['canvas'],'owner_return_frame_number':a['frames'],'finished_frame_number':b['frames'],'frame_count_delta':b['frames']-a['frames'],'frame_bookkeeping':'counted' if b['frames']==a['frames']+1 else 'uncounted','owner_started_us':a['related'],'owner_returned_us':a['us'],'finished_us':b['us'],'accepted_presented_us':c['us'],'intersects_begin_barriers':crosses})
    return {'row_count_matches':bool(h and int(h[2])==len(rows)),'omitted':int(h[3]) if h else None,'lock_dropped':int(h[4]) if h else None,'event_kinds':kinds,'observed_canvas_ids':sorted(canvas_ids),'observed_frame_generations':sorted(gens),'exact_pending_op_inventory_sampled':False,'bounded_rows_complete':rows_ok,'minimum_boundaries_complete':minimum,'matched_barrier_entry_terminal_order':order_ok,'matched_begin_barriers_and_result':begin_ok,'matched_end_barrier':end_ok,'actual_begin_result':result[0]['details'] if len(result)==1 else None,'begin_second_absence_reason':absence,'matched_barriers':pairs,'actual_completed_frame_return_finish_accepted_present_joins':joined,'chronology_join_complete':bool(rows_ok and minimum and order_ok and begin_ok and end_ok and joined and len(canvas_ids)==1 and all(x['canvas'] in canvas_ids for x in joined))}

def analyze(text,rc,mode):
    # The actual original result remains independent of instrumented proof.
    lines=text.splitlines();p={'original_exit':rc,'original_verdict':'unqualified','healthy_original_route':False,'causal_capture_complete':False,'timing_qualification':False,'native_completion_or_elision_claim':False}
    if re.search(r'(?im)\b(?:skipped:|no (?:such|headless) GPU|not admitted\b|no such brush|left out)',text) or lines.count('running 1 test')!=1:return p
    summary=[(i,l) for i,l in enumerate(lines) if l.startswith('a transform begun as the frames still lay a stroke ')]
    if len(summary)!=1:return p
    sm=re.fullmatch(r'a transform begun as the frames still lay a stroke \((true|false)\): waited (\d+) ms; (\d+) stamps laid by renders that showed nothing',summary[0][1]);
    if not sm:return p
    p['actual_original_summary']={'laying':sm[1]=='true','waited_rounded_ms':int(sm[2]),'unshown_stamps':int(sm[3])}
    if rc==0 and lines.count('test '+SELECTED+' ... ok')==1 and len(re.findall(r'^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; 42 filtered out;',text,re.M))==1:p['original_verdict']='passed'
    elif rc==101 and lines.count('test '+SELECTED+' ... FAILED')==1 and len(re.findall(r'^test result: FAILED\. 0 passed; 1 failed; 0 ignored; 0 measured; 42 filtered out;',text,re.M))==1 and len(re.findall(r"(?m)^thread '[^']+' \(\d+\) panicked at crates/core/src/touch_gpu_tests\.rs:\d+:\d+:$",text))==1 and text.count(' panicked at ')==1 and len(re.findall(r"(?m)^\s*(?:no transform began|waited past the frames' bound: .+|didn't wait for the frames: .+)$",text))==1:p['original_verdict']='failed'
    else:return p
    prefixes=('DRY_DUAL_RESIDENT_DYNAMIC ','DRY_RULE_PAIR_OPPORTUNITY ','DRY_RULE_PAIR_NATIVE ','DRY_RULE_SUPERSEDENCE ','DRY_RULE_SUPERSEDENCE_CLOCK ');marks=[[ (i,l) for i,l in enumerate(lines) if l.startswith(x)] for x in prefixes]
    if any(len(m)!=1 for m in marks) or not all(marks[i][0][0]<marks[i+1][0][0] for i in range(4)) or marks[-1][0][0]>=summary[0][0]:return p
    d=re.fullmatch(r'DRY_DUAL_RESIDENT_DYNAMIC requested="resident" mode_matches=true backend=Vulkan adapter=(.+) actual_windows=(\d+) gpu_errors=0 gpu_lost=false note=Some\(DryDualResidentNote \{ (.*) \}\)',marks[0][0][1]);
    if not d or 'llvmpipe' not in d[1]:return p
    dry=parse_fields(d[3],DRY_FIELDS,{'resident','renderer_omission','capture_valid'});o=re.fullmatch(r'DRY_RULE_PAIR_OPPORTUNITY gpu_errors=0 gpu_lost=false note=Some\(DryRulePairNote \{ (.*) \}\)',marks[1][0][1]);pair=parse_fields(o[1],PAIR_FIELDS,{'capture_valid'}) if o else None
    n=re.fullmatch(r'DRY_RULE_PAIR_NATIVE requested="'+mode+r'" gpu_errors=0 gpu_lost=false note=Some\(DryRulePairNativeNote \{ (.*) \}\)',marks[2][0][1]);native=parse_fields(n[1],NATIVE_FIELDS,{'paired','capture_valid'}) if n else None
    if not dry or not pair or not native:return p
    actual=int(d[2]);p.update(dry_note=dry,pair_opportunity_note=pair,native_pair_note=native)
    good_dry=(dry['resident'] and dry['capture_valid'] and not dry['renderer_omission'] and dry['faults']==0 and dry['eligible_strokes']==dry['selected_strokes']==dry['terminal_commits']==1 and dry['ineligible_strokes']==0 and 0<dry['terminal_windows']<=actual==dry['attempted_windows']==dry['resident_windows'] and dry['windowed_windows']==dry['windowed_dispatches']==dry['windowed_synthesis_dispatches']==0 and dry['resident_dispatches']>0 and dry['resident_synthesis_dispatches']>0 and dry['resident_growths']>0 and 0<dry['max_resident_plane_bytes']<=32*MIB and dry['max_resident_storage_bytes']>dry['max_resident_plane_bytes'] and dry['texture_to_buffer_calls']==dry['buffer_to_texture_calls']==0 and dry['copy_payload_bytes']>0)
    elig=pair['eligible'];sc=pair['eligible_scopes'];mx=pair['max_pairs_in_scope'];good_pair=(pair['capture_valid'] and pair['invalid']==0 and pair['owned_scopes']==pair['returned_scopes']>0 and pair['considered']>0 and sum(pair[k] for k in ('rejected_shape','rejected_next','rejected_timestamp','rejected_owner','rejected_rule','single_rule'))==pair['considered'] and sum(pair[k] for k in ('rejected_before_synth','rejected_mark_tip','rejected_window','eligible'))==pair['single_rule'] and pair['timestamp_absent']+pair['timestamp_exhausted']==pair['single_rule']+pair['rejected_rule'] and (elig==sc==mx==0 or 0<sc<=elig and 0<mx<=elig) and sc<=pair['returned_scopes'] and elig<=dry['resident_synthesis_dispatches'] and elig<=actual-dry['terminal_windows'])
    good_native=(native['paired']==(mode=='paired') and native['capture_valid'] and native['faults']==0 and native['accepted_rules']==native['recorded_rules']>0 and native['recorded_rules']==native['rule_passes']+native['pairs'] and native['deferred_rules']==native['pairs']+native['ordinary_fallbacks'] and 0<native['synth_passes']<=native['synth_dispatches']<=dry['resident_synthesis_dispatches'] and native['pairs']<=native['synth_passes'] and native['pairs']<=elig and (native['pairs']>0 if mode=='paired' else native['deferred_rules']==native['pairs']==native['ordinary_fallbacks']==0))
    p['healthy_original_route']=bool(good_dry and good_pair and good_native and sm[1]=='true' and int(sm[3])==0)
    # Chronology completeness is separate from valid original/native route.
    # A genuine RED healthy original may continue the fixed cohort even if
    # this diagnostic's bounded rows were dropped (no causal credit then).
    head=[l for l in lines if l.startswith('STROKE_DRAIN_V2_COMPLETE ')];rows=[l for l in lines if l.startswith('STROKE_DRAIN_V2 ')];p['chronology_rows']=len(rows);p['chronology_header']=head
    h=re.fullmatch(r'STROKE_DRAIN_V2_COMPLETE deadline_us=(\d+) rows=(\d+) omitted=(\d+) lock_dropped=(\d+) repeated_cuts=(\d+) wake_requests=(\d+) last_cut_at_us=(?:None|Some\(-?\d+\)) last_cut=.* complete_rows=(true|false) pending_op_inventory=not_sampled not_timing_qualification=true',head[0]) if len(head)==1 else None
    chronology=chrono_boundaries(rows,h);p['chronology_summary']=chronology;chrono_ok=chronology['chronology_join_complete'];canvas_ids=set(chronology['observed_canvas_ids'])
    su=re.fullmatch(r'DRY_RULE_SUPERSEDENCE canvas=Some\((\d+)\) gpu_errors=0 gpu_lost=false note=Some\(DryRuleSupersedenceNote \{ (.*), geometric_events: (\[.*\]) \}\)',marks[3][0][1]);clock=re.fullmatch(r'DRY_RULE_SUPERSEDENCE_CLOCK canvas=Some\((\d+)\) actual_tool_start_deadline_us=Some\(\((\d+), (\d+)\)\)',marks[4][0][1]);
    if not su:return p
    sup=parse_fields(su[2],SUPER_FIELDS,{'capture_valid'});
    if not sup:return p
    ev=ast.literal_eval(su[3]);p['supersedence_note']=sup;p['geometric_event_count']=len(ev) if isinstance(ev,list) else None
    shape=(isinstance(ev,list) and len(ev)<=4096 and all(isinstance(e,tuple) and len(e)==4 and all(type(v) is int and 0<=v<(1<<64) for v in e) and e[1] in (1,2,3) and e[2]>0 and 0<=e[3]<=7 for e in ev));
    if not shape:return p
    monotonic=all(a[0]<=b[0] for a,b in zip(ev,ev[1:]));p['geometric_event_timestamps_nondecreasing']=monotonic
    si=('source_rejected','no_previous','nonconsecutive','cut_changed','identity_changed','exact_equal_inputs','equal_rect_only','contained_rect_only','noncontained');sok=(sup['capture_valid'] and sup['invalid']==0 and sup['owned_scopes']==sup['returned_scopes']==pair['owned_scopes'] and sup['render_pieces']>0 and sum(sup[k] for k in si)==sup['lower_attested']==sup['actual_old_pairs']==elig and sup['exact_equal_clock_barrier']+sup['exact_equal_clock_free']==sup['exact_equal_inputs'] and len(ev)==sup['exact_equal_inputs']+sup['equal_rect_only']+sup['contained_rect_only'] and all(sum(e[1]==i for e in ev)==sup[k] for i,k in ((1,'exact_equal_inputs'),(2,'equal_rect_only'),(3,'contained_rect_only'))) and sum(e[2] for e in ev if e[1]==1)==sup['exact_equal_previous_area'] and sum(e[2] for e in ev if e[1]==3)==sup['containment_previous_area'] and sum(e[1]==1 and e[3]==0 for e in ev)==sup['exact_equal_clock_free'])
    p['supersedence_accounting_admissible']=bool(sok);cid=int(su[1]);anchor=bool(clock and int(clock[1])==cid and abs(int(clock[3])-int(clock[2])-3000000)<=1 and canvas_ids=={cid});p['same_canvas_clock_anchor']=anchor
    p['causal_capture_complete']=bool(p['healthy_original_route'] and chrono_ok and sok and anchor and monotonic);p['capture_completeness_is_recording_join_not_causal_gpu_completion_or_timing']=True
    if p['causal_capture_complete']:
        start,end=int(clock[2]),int(clock[3]);inside=[e for e in ev if start+1<e[0]<end-1];p['original_tool_clock_us']=[start,end]
        p['strictly_inside_tool_window_recorded_geometry_only']={'exact_equal_inputs':sum(e[1]==1 for e in inside),'equal_rect_only':sum(e[1]==2 for e in inside),'contained_rect_only':sum(e[1]==3 for e in inside),'exact_equal_clock_free':sum(e[1]==1 and e[3]==0 for e in inside),'ambiguous_rounded_boundary':sum(abs(e[0]-start)<=1 or abs(e[0]-end)<=1 for e in ev),'outside_or_ambiguous':len(ev)-len(inside)}
    return p
def guarded(argv,cwd,env,timeout,log,samples,volumes):
    start=time.monotonic();free=lambda:min(shutil.disk_usage(v).free//MIB for v in volumes);last=free();minimum=last;drops=deque(maxlen=6);stop=None
    require(last>=WARN,'pre-launch warning floor')
    with log.open('xb') as out,samples.open('a') as rec,subprocess.Popen(argv,cwd=cwd,env=env,start_new_session=True,stdout=out,stderr=subprocess.STDOUT) as p:
        while True:
            now=free();minimum=min(minimum,now);drops.append(max(0,last-now));last=now;reserve=max(128,2*max(drops));rec.write(json.dumps({'stage':log.name,'elapsed_s':round(time.monotonic()-start,3),'free_mib':now,'projected_reserve_mib':reserve})+'\n');rec.flush()
            if now<=HARD:stop='hard floor'
            elif now-reserve<=HARD:stop='projected hard-floor threat'
            elif now<WARN:stop='warning floor'
            elif time.monotonic()-start>=timeout:stop='timeout'
            if stop:
                if p.poll() is None:
                    try:os.killpg(p.pid,signal.SIGTERM)
                    except ProcessLookupError:pass
                    try:p.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        try:os.killpg(p.pid,signal.SIGKILL)
                        except ProcessLookupError:pass
                        p.wait()
                rc=124 if stop=='timeout' else 125;break
            if p.poll() is not None:rc=p.returncode;break
            time.sleep(1)
        final=free();minimum=min(minimum,final)
        if final<=HARD or final<WARN:rc=125;stop='final post-output floor'
        if stop:out.write(('\nHOSTED_GUARD_HOLD '+stop+'\n').encode());out.flush()
    return {'exit':rc,'elapsed_seconds':round(time.monotonic()-start,3),'minimum_free_mib':minimum,'final_free_mib':final,'guard_stop':stop,'log_sha256':digest(log),'log_bytes':log.stat().st_size}
def main():
    require(len(sys.argv)==4,'usage: runner.py <source> <wrapper> <fresh-owned-run-root>');src,wrapper,root=map(lambda x:Path(x).resolve(),sys.argv[1:]);evidence=root/'evidence';require(src.is_relative_to(root) and wrapper.is_relative_to(root) and evidence.is_dir() and not (evidence/'receipt.json').exists(),'wrong isolated hosted workspace')
    report={'schema':'menrva-hosted-causal-transform-abba-v1','diagnostic_only':True,'one_job_one_link_fixed_ABBA':True,'original_gate_unchanged':True,'canonical_ci_qualified':False,'physical_gpu_completion_claim':False,'native_elision_implementation_claim':False,'hosted_run_id':os.environ.get('GITHUB_RUN_ID'),'wrapper_sha':os.environ.get('GITHUB_SHA'),'arms':[]}
    def save():(evidence/'receipt.json').write_text(json.dumps(report,indent=2)+'\n')
    save()
    try:
        report['source']=materialize(src,wrapper,evidence);save();require(shutil.disk_usage(root).free//MIB>=START,'insufficient actual fresh hosted link admission')
        for kind in ('home','cargo','tmp','target','xdg','witness'):(root/kind).mkdir(mode=0o700)
        icd=Path(os.environ['VK_DRIVER_FILES']);require(icd.is_file() and os.environ['VK_ICD_FILENAMES']==str(icd) and 'libvulkan_lvp' in json.loads(icd.read_text())['ICD']['library_path'],'exclusive actual software Vulkan ICD required')
        tool=Path(os.environ['PINNED_CARGO']).resolve();rustc=Path(os.environ['PINNED_RUSTC']).resolve();require(tool.is_file() and rustc.is_file() and tool.parent==rustc.parent and tool.name=='cargo' and rustc.name=='rustc','missing actual pinned toolchain')
        env={'PATH':str(tool.parent)+':/usr/bin:/bin','LANG':'C.UTF-8','HOME':str(root/'home'),'CARGO_HOME':str(root/'cargo'),'CARGO_TARGET_DIR':str(root/'target'),'TMPDIR':str(root/'tmp'),'XDG_RUNTIME_DIR':str(root/'xdg'),'CARGO_INCREMENTAL':'0','CARGO_BUILD_JOBS':'1','CARGO_TERM_COLOR':'never','RUSTC':str(rustc),'RUST_TEST_THREADS':'1','WGPU_BACKEND':'vulkan','VK_DRIVER_FILES':str(icd),'VK_ICD_FILENAMES':str(icd),'PROCRAFT_REQUIRE_SOFTWARE_VULKAN':'1','MENRVA_MIGRATION_WITNESS_DIR':str(root/'witness')}
        versions={p.name:subprocess.check_output([str(p),'--version'],cwd=src,env=env,text=True,timeout=30).strip() for p in (tool,rustc)};require(all(re.match(k+r' 1\.99\.0(?:\s|$)',v) for k,v in versions.items()),'wrong pinned Rust/cargo version')
        report['hosted_toolchain']=versions;report['actual_icd_sha256']=digest(icd);report['dependency_lock']=LOCK;report['compile_flag']='MENRVA_STROKE_DRAIN_TRACE=1';report['actual_package_profile_overrides']=CONFIG;report['runtime_flags_common']=RUNTIME;save()
        build_env={**env,'MENRVA_STROKE_DRAIN_TRACE':'1'};cmd=[str(tool)];
        for c in CONFIG:cmd+=['--config',c]
        cmd+=['-v','test','--locked','-p','menrva-core','--lib','--features',FEATURE,'--no-run','--message-format=json'];report['build_argv']=cmd;samples=evidence/'resource-samples.jsonl';buildlog=evidence/'build.log';volumes=(root,src,root/'target')
        report['compile']=guarded(cmd,src,build_env,2400,buildlog,samples,volumes);save();print('Actual hosted compile',report['compile'],flush=True)
        if report['compile']['exit']!=0:return report['compile']['exit']
        events=[];raw=buildlog.read_text(errors='replace')
        for row in raw.splitlines():
            try:x=json.loads(row)
            except ValueError:continue
            if isinstance(x,dict):events.append(x)
        finish=[e for e in events if e.get('reason')=='build-finished'];require(len(finish)==1 and finish[0].get('success') is True,'actual Cargo success event missing')
        (evidence/'cargo-events.json').write_text(json.dumps(events,indent=2)+'\n');gpu=[e for e in events if e.get('reason')=='compiler-artifact' and e.get('target',{}).get('name')=='menrva_gpu' and e.get('target',{}).get('kind')==['lib'] and Path(e['manifest_path']).resolve()==src/'crates/gpu/Cargo.toml'];core=[e for e in events if e.get('reason')=='compiler-artifact' and e.get('target',{}).get('name')=='menrva_core' and e.get('profile',{}).get('test') and e.get('executable') and Path(e['manifest_path']).resolve()==src/'crates/core/Cargo.toml'];require(len(gpu)==len(core)==1,'actual exact GPU/core emitted events missing')
        for event,test in ((gpu[0],False),(core[0],True)):
            p=event['profile'];require(event['fresh'] is False and sorted(event['features'])==FEATURES and p['opt_level']=='1' and p['debuginfo'] in (0,None) and p['debug_assertions'] and p['overflow_checks'] and p['test']==test,'wrong actual emitted feature/profile')
        gcmd=[l for l in raw.splitlines() if 'Running `' in l and '--crate-name menrva_gpu ' in l and '--crate-type lib' in l];ccmd=[l for l in raw.splitlines() if 'Running `' in l and '--crate-name menrva_core ' in l and '--test' in l];require(len(gcmd)==len(ccmd)==1,'actual expected rustc invocations missing')
        for l in gcmd+ccmd:require('-C opt-level=1' in l and '-C debug-assertions=on' in l and not re.search(r'-C debuginfo=[1-9]',l) and sorted(re.findall(r'--cfg\s+[\x27\x22]?feature="([^"\s]+)"',l))==FEATURES,'actual verbose Rust features/flags mismatch')
        require('-C strip=debuginfo' in ccmd[0] and '-C strip=' not in gcmd[0],'actual only core strip required')
        ext=re.findall(r'--extern menrva_gpu=([^\s\x60]+)',ccmd[0]);require(len(ext)==1 and ext[0] in gpu[0]['filenames'],'actual emitted GPU extern not bound');product=Path(ext[0]);exe=Path(core[0]['executable']);require(str(exe) in core[0]['filenames'] and all(p.is_file() and not p.is_symlink() and p.resolve().is_relative_to(root/'target') for p in (product,exe)),'invalid actual newly emitted native paths')
        elf=subprocess.check_output(['/usr/bin/readelf','--wide','-S',str(exe)],text=True,timeout=30);require('.symtab' in elf and re.search(r'\.(?:debug_|zdebug_)',elf) is None,'actual core strip/symbol monitor failed')
        hashes={str(p):digest(p) for p in (product,exe)};report['artifact']={'exe_sha256':hashes[str(exe)],'exe_bytes':exe.stat().st_size,'actual_core_event':core[0],'actual_GPU_event':gpu[0],'actual_GPU_extern_sha256':hashes[str(product)],'gpu_path':str(product),'actual_core_verbose_command_sha256':sha(ccmd[0].encode()),'actual_GPU_verbose_command_sha256':sha(gcmd[0].encode())};save()
        links=[]
        for e in events:
            if e.get('reason')=='build-script-executed':
                for part in e.get('linked_paths',[]):
                    x=Path(part.split('=',1)[-1]).resolve()
                    if x.is_dir() and x.is_relative_to(root/'target'):links.append(str(x))
        libdir=subprocess.check_output([str(rustc),'--print','target-libdir'],cwd=src,env=env,text=True,timeout=30).strip();require(Path(libdir).is_dir(),'actual Rust target runtime path absent')
        child={**env,'LD_LIBRARY_PATH':os.pathsep.join(dict.fromkeys(links+[str(root/'target/debug/deps'),str(root/'target/debug'),libdir]))};cwd=src/'crates/core'
        for tag,opts in (('all',[]),('ignored',['--ignored'])):
            lp=evidence/(tag+'-inventory.log');r=guarded([str(exe),*opts,'--list','--format','pretty'],cwd,child,120,lp,samples,volumes);require(r['exit']==0,'actual inventory failure');names=[l for l in lp.read_text().splitlines() if l.endswith(': test')];require((len(names)==43 and names.count(SELECTED+': test')==1) if tag=='all' else SELECTED+': test' not in names,'original selector absent or ignored');report[tag+'_inventory']=r;save()
        for label,mode in ARMS:
            require(digest(exe)==hashes[str(exe)] and digest(product)==hashes[str(product)],'immutable emitted native artifact changed')
            current={**child,**RUNTIME,MODE:mode};log=evidence/('transform-'+label+'.log');result=guarded([str(exe),'--exact',SELECTED,'--test-threads=1','--color','never','--format','pretty','--show-output'],cwd,current,300,log,samples,volumes)
            try:proof=analyze(log.read_text(errors='replace'),result['exit'],mode)
            except (ValueError,TypeError,KeyError,SyntaxError) as exc:proof={'original_verdict':'unqualified','healthy_original_route':False,'causal_capture_complete':False,'parser_error':repr(exc)}
            report['arms'].append({'label':label,'mode':mode,'runtime_flags':{**RUNTIME,MODE:mode},'test':result,'proof':proof});save();print(label,mode,'original',proof['original_verdict'],'actual route',proof['healthy_original_route'],'causal complete',proof['causal_capture_complete'],flush=True)
            if result['guard_stop'] or proof['original_verdict']=='unqualified' or not proof['healthy_original_route']:break
        require(tree(src)==PROJECTED_TREE,'actual source index changed during native cohort');raw_manifest(src,PROJECTED_TREE,3099,PROJECTED_PATHS_SHA);require(all(digest(Path(p))==h for p,h in hashes.items()),'actual native artifact changed');report['unchanged_source_and_artifact']=True
        report['complete_predeclared_ABBA']=len(report['arms'])==4;report['all_original_assertions_passed']=report['complete_predeclared_ABBA'] and all(x['proof']['original_verdict']=='passed' for x in report['arms']);report['all_healthy_routes']=report['complete_predeclared_ABBA'] and all(x['proof']['healthy_original_route'] for x in report['arms']);report['all_causal_receipts_complete']=report['complete_predeclared_ABBA'] and all(x['proof']['causal_capture_complete'] for x in report['arms']);save()
        return 0 if report['all_original_assertions_passed'] and report['all_healthy_routes'] and report['all_causal_receipts_complete'] else 1
    except (Hold,OSError,ValueError,KeyError,subprocess.SubprocessError) as exc:
        report['hold']=repr(exc);save();print('HOLD',repr(exc),flush=True);return 2
if __name__=='__main__':sys.exit(main())
