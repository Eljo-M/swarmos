# SPDX-License-Identifier: MIT
"""Exercise private fixture identities only. No credentials, window activation or physical input."""
import concurrent.futures, ctypes, hashlib, json, os, re, secrets, subprocess, sys, threading, time
from pathlib import Path
root=Path(__file__).resolve().parent
os.chdir(root)
lease=root/'owned.lease'
control=root/'control.json'
mode=sys.argv[1]
if mode=='close':
    token=sys.argv[2]
    assert re.fullmatch('[0-9a-f]{12}',token) and json.loads(control.read_bytes())=={'token':token}
    (root/(token+'.stop')).touch(exist_ok=False)
    print('Requested fixture close.')
    sys.exit()
assert mode in ('test','hold') and not control.exists() and not lease.exists()
token=secrets.token_hex(6)
signal=root/(token+'.stop')
assert not signal.exists()
pins=json.loads((root/'pins.json').read_bytes())
paths={'fixture':root/'Owned.exe','release':root/'runtime/SwarmActions.exe','testOnly':root/'test/SwarmActions.exe'}
for name,path in paths.items():assert hashlib.sha256(path.read_bytes()).hexdigest()==pins[name]
env={k:os.environ[k] for k in ('SystemRoot','WINDIR','TMP','TEMP')}
def launch(role,args):
    return subprocess.Popen([str(paths[role])]+args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
              cwd=root,creationflags=subprocess.CREATE_NO_WINDOW,env=env)
def call(proc,lines,code=0):
    out,err=proc.communicate(''.join(s+'\n' for s in lines).encode(),timeout=18)
    assert proc.returncode==code, (proc.args[1:],proc.returncode,code,err[:290],len(out))
    if code:
        assert not out.strip()
        return
    return json.loads(out)
screen=next(s for s in call(launch('release',['displays']),[]) if s['primary'])
env['SWARM_APPROVED_DISPLAY']=json.dumps(screen,separators=(',',':'))
display=screen['id']
getfg=ctypes.windll.user32.GetForegroundWindow
getfg.restype=ctypes.c_void_p
initial=getfg()
assert initial
change=threading.Event()
finish=threading.Event()
def monitor():
    while not finish.wait(.005):
        if getfg()!=initial:change.set()
observer=threading.Thread(target=monitor,daemon=True)
observer.start()
fixtures=[]
lines=[]
ownedfiles=[]
report={'test_only':True,'sha256':pins}
def create(path,body):
    with path.open('x',encoding='ascii') as f:
        ownedfiles.append(path)
        f.write(body)
def probe(overlay):
    with concurrent.futures.ThreadPoolExecutor(2) as workers:
        procs=[launch('testOnly',['access-observe','--display']) for _ in windows]
        time.sleep(.35) # workers block until receiving their complete requests
        futures=[workers.submit(call,p,[w['id'],str(i),str(int(overlay)),display]) for i,(w,p) in enumerate(zip(windows,procs))]
        results=[f.result() for f in futures]
    timings=[]
    for i,r in enumerate(results):
        assert (r['target'],r['slot'],r['overlay'])==(windows[i]['id'],i,overlay)
        assert r['hz']==results[0]['hz'] and 0<r['start_tick']<r['end_tick']
        controls=r['controls']
        labels={c['label'] for c in controls}
        assert len(controls)==6 and labels=={'Show grid','Show details','Notes','Show preview','Show ruler','Word wrap'},labels
        assert all(screen['x']<=c['x']<screen['x']+screen['width'] and screen['y']<=c['y']<screen['y']+screen['height'] for c in controls)
        assert [m['id'] for m in r['marked']]==([c['id'] for c in controls] if overlay else [])
        times=[m['elapsed_ms'] for m in r['marked']]
        assert times==sorted(set(times)) and all(0<=t<=14500 for t in times)
        timings.append(times)
    hz=results[0]['hz']
    overlap=min(r['end_tick'] for r in results)-max(r['start_tick'] for r in results)
    assert overlap>0,overlap
    record={'counts':[len(r['controls']) for r in results],'scan_ms':[round((r['end_tick']-r['start_tick'])*1000/hz,3) for r in results],
            'scan_overlap_ms':round(overlap*1000/hz,3),'arrival_ms':timings}
    if overlay:
        arrivals=[[t+results[i]['start_tick']*1000/hz for t in row] for i,row in enumerate(timings)]
        shared=min(a[-1] for a in arrivals)-max(a[0] for a in arrivals)
        assert shared>0
        record['first_to_last_arrival_overlap_ms']=round(shared,3)
    report['on' if overlay else 'off']=record
    return [r['controls'] for r in results]
try:
    for side in ['left','right']:
        p=launch('fixture',[side])
        fixtures.append(p)
        identity=p.stdout.readline().decode().strip()
        assert re.fullmatch(r'[0-9]+\|[0-9]+\|[0-9]+',identity) and identity.split('|')[1]==str(p.pid)
        lines.append(identity)
    create(lease,'\n'.join(lines)+'\n')
    windows=call(launch('testOnly',['access-list','--display']),[display])
    assert len(windows)==2
    for i,w in enumerate(windows):
        assert w['app']=='Owned' and w['title']==['Atlas Reader Fixture','Maple Reader Fixture'][i]
        assert '|'.join([w['hwnd'],str(w['pid']),w['started']])==lines[i]
        assert re.fullmatch('[0-9a-f]{64}',w['id'])
    if mode=='hold':
        create(control,json.dumps({'token':token}))
        print(json.dumps({'mode':'held','fixtures':windows,'close_token':token,'max_seconds':150}),flush=True)
        deadline=time.monotonic()+150
        while not signal.exists() and time.monotonic()<deadline and all(p.poll() is None for p in fixtures):
            time.sleep(.2)
    else:
        # Invalid request to the real production CLI is rejected before window enumeration.
        call(launch('release',['access-observe','--display']),[windows[0]['id'],'4','0',display],6)
        call(launch('testOnly',['access-observe','--display']),['0'*64,'0','0',display],12)
        assert probe(False)==probe(True)
finally:
    if signal.exists():signal.unlink()
    for path in ownedfiles:path.unlink()
    returned=[]
    for p in fixtures:
        out,err=p.communicate(b'CLOSE\n',timeout=6)
        returned.append((p.returncode,out.strip()))
    finish.set()
    observer.join()
    print('Fixture closure:',returned,flush=True)
    assert all(rc==0 and out==b'effects=0' for rc,out in returned)
if mode=='test':
    report['foreground_unchanged']=getfg()==initial and not change.is_set()
    report['fixture_activations_or_edits']=0
    assert report['foreground_unchanged']
    print(json.dumps(report,indent=2))
    (root/'proof.json').write_text(json.dumps(report,indent=2)+'\n',encoding='ascii')
