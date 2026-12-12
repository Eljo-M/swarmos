# SPDX-License-Identifier: MIT
"""Scoped lab, no dynamic model selection."""
from pathlib import Path
import runpy,argparse,json,base64,hashlib,os,sys,stat,subprocess,zlib,secrets,time,threading
root=Path(__file__).resolve().parent
digest=lambda b:hashlib.sha256(b).hexdigest()
cat=runpy.run_path(str(root/'catalog.py'))
pin,weights,checked=cat['LOCK'],cat['BASE'],cat['read_file']
wsl=[str(Path(os.environ['SystemRoot'])/'System32'/'wsl.exe'),'-d','SwarmOS-L2','-u','swarm','--cd','/tmp','--exec']
env={k:v for k,v in os.environ.items() if k.upper() in {'SYSTEMROOT','WINDIR','SYSTEMDRIVE','COMSPEC','PATH','PROGRAMDATA','LOCALAPPDATA'}}
unit='swarmos-lora29-'+secrets.token_hex(12)+'.service'
limits=['NoNewPrivileges=yes','MemoryMax=8192M','MemorySwapMax=0','CPUQuota=200%','TasksMax=128','RuntimeMaxSec=300','TimeoutStopSec=3','KillMode=control-group','PrivateNetwork=yes','WorkingDirectory=/tmp','TemporaryFileSystem=/tmp:rw,nosuid,nodev,mode=1777,size=2200M','ProtectHome=yes','LimitCORE=0','RestrictAddressFamilies=AF_UNIX']
def stop():
    subprocess.run(wsl+['/usr/bin/systemctl','--user','stop',unit],env=env,stdin=-3,stdout=-3,stderr=-3,timeout=10)
def run(mode,cache,output,model):
    assert mode in ('packages','load','train')
    raw=cat['manifest']()
    cases,worker,controller=cat['sources']()
    if {p.name for p in cache.iterdir()}!={i['file'] for i in json.loads(raw)}:
        raise ValueError('Unexpected cache inventory')
    boot="import base64,zlib;exec(zlib.decompress(base64.b64decode('"+base64.b64encode(zlib.compress(controller,9)).decode()+"')))"
    argv=wsl+['/usr/bin/systemd-run','--user','--quiet','--wait','--pipe','--collect','--service-type=exec','--unit='+unit]+[i for s in limits for i in ('-p',s)]+['/usr/bin/python3','-I','-B','-S','-c',boot,mode]
    out=output/('run-'+secrets.token_hex(5));out.mkdir()
    evidence=dict(mode=mode,worker=digest(worker),controller=digest(controller),manifest=pin,fixture=digest(cases),model=None if mode=='packages' else weights,events=[])
    def save(): (out/'events.json').write_text(json.dumps(evidence,indent=2))
    print('Evidence',out.name,'mode',mode,flush=True)
    start=time.monotonic()
    p=subprocess.Popen(argv,stdin=-1,stdout=-1,stderr=-3,creationflags=subprocess.CREATE_NO_WINDOW,env=env)
    timer=threading.Timer(310,stop);timer.daemon=True;timer.start()
    def line():
        r=json.loads(p.stdout.readline(900000))
        if r['stage']=='artifact':
            for fn in ['adapter_model.safetensors','adapter_config.json']:
                b=base64.b64decode(r.pop(fn),validate=True);assert digest(b)==r[fn+'.sha256'] and len(b)<=500000
                with (out/fn).open('xb') as f:f.write(b)
        evidence['events'].append([round(time.monotonic()-start,3),r])
        save();print(evidence['events'][-1][0],json.dumps(r)[:900],flush=True)
        if r['stage']=='error':raise RuntimeError('guest refused')
        return r['stage']
    try:
        assert line()=='ready'
        for b in [raw,worker,cases]:
            p.stdin.write(len(b).to_bytes(4,'little')+b)
        for entry in json.loads(raw):
            folder=cache
            p.stdin.write(checked(folder/entry['file'],entry['bytes'],entry['sha256']))
        p.stdin.flush()
        assert line()=='runtime'
        if mode!='packages':
            p.stdin.write(checked(model,491400032,weights));p.stdin.flush()
        p.stdin.close()
        while line()!='finished':pass
        assert p.wait(timeout=8)==0
    finally:
        timer.cancel()
        if p.poll() is None:
            try:p.wait(timeout=5)
            except subprocess.TimeoutExpired:stop();p.wait(timeout=10)
        s=subprocess.run(wsl+['/usr/bin/systemctl','--user','is-active',unit],env=env,stdin=-3,stdout=-1,stderr=-3,timeout=10)
        evidence['service']=s.stdout.decode().strip()
        save();print('Service',evidence['service'])
        if evidence['service'] not in ('inactive','unknown','failed'):raise RuntimeError('service state')
def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('mode',choices=['packages','load','train'])
    cli.add_argument('--cache',required=True)
    cli.add_argument('--output',required=True,help='Dedicated existing directory outside the cache')
    cli.add_argument('--model',help='Only the reviewed 0.5B GGUF is accepted')
    args=cli.parse_args()
    if sys.platform!='win32' or sys.version_info<(3,12):cli.error('Windows Python 3.12 required')
    cache=cat['fixed'](args.cache)
    output=cat['fixed'](args.output)
    if not cache.is_dir() or not output.is_dir() or len(output.parts)<2 or output.is_relative_to(cache):
        cli.error('Select separate directories on a local fixed drive')
    if (args.mode=='packages') != (args.model is None):cli.error('Select a model for load or train only')
    model=None if not args.model else cat['fixed'](args.model)
    if model is not None and model.suffix.lower()!='.gguf':cli.error('Select a GGUF file')
    run(args.mode,cache,output,model)
if __name__=='__main__':
    try:main()
    except Exception as exc:raise SystemExit('Lab failed. '+type(exc).__name__) from None
