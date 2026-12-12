# SPDX-License-Identifier: MIT
"""Host side. Fixed audited operator QA only, no arbitrary input file or command."""
import os,sys,subprocess,secrets,threading,time,json,hashlib,stat,base64,zlib,runpy
from pathlib import Path
base=Path(__file__).resolve().parent
pin='6eda096fdbd6c5c4cf9c9215cb68b91d1d4cd0396311e9fbebff643a563a1eba'

weights='74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db'
wsl=[str(Path(os.environ['SystemRoot'])/'System32'/'wsl.exe'),'-d','SwarmOS-L2','-u','swarm','--cd','/tmp','--exec']
env={k:v for k,v in os.environ.items() if k.upper() in {'SYSTEMROOT','WINDIR','SYSTEMDRIVE','COMSPEC','PATH','PROGRAMDATA','LOCALAPPDATA'}}
unit='swarmos-unsloth26-'+secrets.token_hex(12)+'.service'
limits=['NoNewPrivileges=yes','MemoryMax=4096M','MemorySwapMax=0','CPUQuota=200%','TasksMax=256','RuntimeMaxSec=180','TimeoutStopSec=3','KillMode=control-group','PrivateNetwork=yes','WorkingDirectory=/tmp','TemporaryFileSystem=/tmp:rw,nosuid,nodev,mode=1777,size=2200M','ProtectHome=yes','LimitCORE=0','RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX']
def checked(p,h,n):
    s=p.lstat()
    if not stat.S_ISREG(s.st_mode) or s.st_file_attributes & (0x400 | 0x1000 | 0x40000 | 0x400000) or s.st_nlink!=1 or s.st_size!=n or p.resolve()!=p: raise ValueError('Unexpected file type')
    data=p.read_bytes()
    if hashlib.sha256(data).hexdigest()!=h: raise ValueError('Digest mismatch')
    return data
def stop():
    subprocess.run(wsl+['/usr/bin/systemctl','--user','stop',unit],env=env,stdin=-3,stdout=-3,stderr=-3,timeout=10)
def start(args):
    mode,cache,model=args.mode,args.cache,args.model
    if mode not in ('check','load','test','bridge'):raise RuntimeError('Bad QA mode')
    stream=sys.stderr if mode=='bridge' else sys.stdout
    if mode=='bridge':
        bridge=runpy.run_path(str(base/'bridge.py'))
        bridge['require_pipes']()
    raw=(base/'candidate.json').read_bytes()
    if hashlib.sha256(raw).hexdigest()!=pin:raise ValueError('Manifest')
    info=json.loads(raw)
    items=info['wheels']+[info['llama']]
    if {x.name for x in cache.iterdir()}!={x['file'] for x in items}:raise ValueError('Unexpected cache inventory')
    script=(base/'guest.py').read_bytes()
    if mode=='bridge':
        # Require the fixed reviewed message body. No external task input.
        exact=dict(model='Qwen2.5-0.5B-Instruct-Q4_K_M',max_tokens=384,temperature=0.3,seed=126,stream=False,enable_tools=False,messages=[
            dict(role='system',content="Answer the request accurately and concisely. Avoid unnecessary introductions. Only produce text. Do not claim to have used tools, verified facts, or changed the computer. Follow the current request's language and output format. Otherwise respond in the user's language."),
            dict(role='user',content='What is 2 plus 3? Reply with one digit only.')])
        script=script.replace(b'EXACT=None # fixed by host',b'EXACT='+repr(exact).encode())
    boot="import base64,zlib;exec(zlib.decompress(base64.b64decode('"+base64.b64encode(zlib.compress(script,9)).decode()+"')))"
    argv=wsl+['/usr/bin/systemd-run','--user','--quiet','--wait','--pipe','--collect','--service-type=exec','--unit='+unit]+[i for s in limits for i in ('-p',s)]+['/usr/bin/python3','-I','-B','-S','-c',boot,mode]
    t=time.monotonic()
    p=subprocess.Popen(argv,stdin=-1,stdout=-1,stderr=-3,creationflags=subprocess.CREATE_NO_WINDOW,env=env)
    timer=threading.Timer(185,stop)
    timer.daemon=True;timer.start()
    def nextline():
        msg=p.stdout.readline(800)
        if not msg:raise RuntimeError('Unexpected service end')
        v=json.loads(msg)
        if v['status']=='wire':raise RuntimeError('Unexpected vendor payload')
        print(round(time.monotonic()-t,2),json.dumps(v),file=stream,flush=True)
        if v['status']=='error':raise RuntimeError('Guest refused')
        return v
    try:
        if nextline()['status']!='ready':raise ValueError('Preflight')
        p.stdin.write(len(raw).to_bytes(4,'little')+raw)
        for item in items:
            data=checked(cache/item['file'],item['sha256'],item['bytes'])
            p.stdin.write(data)
        p.stdin.flush()
        if nextline()['status']!='runtime':raise ValueError('Runtime')
        if mode!='check':
            data=checked(model,weights,491400032)
            p.stdin.write(data)
            p.stdin.flush()
            del data
        while True:
            stage=nextline()['status']
            if stage=='loaded' and mode=='bridge':
                try:bridge['serve'](p,exact)
                finally:
                    if p.poll() is None:
                        p.stdin.write(b'STOP\n');p.stdin.flush()
            if stage=='finished':break
        if p.wait(timeout=12):raise RuntimeError('Service exit')
    finally:
        timer.cancel()
        if p.poll() is None:
            try:p.wait(timeout=3)
            except subprocess.TimeoutExpired:
                stop()
                p.wait(timeout=10)
        state=subprocess.run(wsl+['/usr/bin/systemctl','--user','is-active',unit],env=env,stdin=-3,stdout=-1,stderr=-3,timeout=10)
        if state.stdout.strip() not in (b'inactive',b'unknown',b'failed'):raise RuntimeError('Service state unknown')
        print('Service closed',state.stdout.decode().strip(),file=stream,flush=True)
if __name__=='__main__':
    try:
        arguments=runpy.run_path(str(base/'scope.py'))['paths']('trial')
        start(arguments)
    except Exception as exc:
        print("Studio QA failed:",type(exc).__name__,file=sys.stderr)
        raise SystemExit(1) from None
