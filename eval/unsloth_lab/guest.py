# SPDX-License-Identifier: MIT
"""Trust anchor and isolated Studio QA in a disposable SwarmOS-L2 transient service."""
import sys,os,hashlib,json,io,zipfile,tarfile,stat,socket,subprocess,threading,time,traceback,re,secrets,http.client
from pathlib import Path
pin='6eda096fdbd6c5c4cf9c9215cb68b91d1d4cd0396311e9fbebff643a563a1eba'
model='Qwen2.5-0.5B-Instruct-Q4_K_M.gguf'
weights='74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db'
port=18183
root=Path('/tmp/qa')
mode=sys.argv[1]
stage='preflight'
diagnostics=[]
def emit(status,**kwargs): print(json.dumps(dict(status=status,**kwargs)),flush=True)
def check(x):
    if not x:raise RuntimeError('state')
def sha(data):return hashlib.sha256(data).hexdigest()
def read(n,h):
    b=sys.stdin.buffer.read(n)
    check(len(b)==n and sha(b)==h)
    return b
def write(file,b,exe=False):
    file.parent.mkdir(parents=True,exist_ok=True)
    with file.open('xb') as f:f.write(b)
    file.chmod(0o555 if exe else 0o444)
def archive(n):
    check(not n.startswith('/') and '\\' not in n and not any(x in ('..','','.') for x in n.split('/')))
def stage_wheels(info):
    total=0
    for w in info['wheels']:
        with zipfile.ZipFile(io.BytesIO(read(w['bytes'],w['sha256']))) as z:
            for r in z.infolist():
                if r.is_dir():continue
                n=r.filename
                archive(n)
                check(not stat.S_ISLNK(r.external_attr>>16) and not n.endswith('.pth') and r.file_size<250000000)
                total+=r.file_size
                check(total<940000000)
                if '.data/scripts/' in n:continue
                write(root/'lib'/n,z.read(r))
    req=info['llama']
    with tarfile.open(mode='r:gz',fileobj=io.BytesIO(read(req['bytes'],req['sha256']))) as tf:
        for r in tf:
            if r.isdir():continue
            n=r.name.removeprefix('./')
            archive(n)
            check('/' not in n and (r.isreg() or r.issym() and '/' not in r.linkname))
            if n in ('llama-server','LICENSE','libllama-server-impl.so') or re.fullmatch(r'lib(llama(-common)?|mtmd|ggml(-base)?|ggml-cpu-[a-z0-9_-]+)\.so(\.\d+)*',n):
                f=tf.extractfile(r)
                write(root/'bin'/n,f.read(),n=='llama-server')
    check(sha((root/'bin/llama-server').read_bytes())=='40e553e6276266a56603147802f14c533d8523a23e49bc74bb415559cd4b5604')
def get(p):return Path(p).read_text().strip()
def preflight():
    check(mode in ('check','load','test','bridge'))
    check(os.getuid()==1000 and [x.split(':')[0].strip() for x in get('/proc/net/dev').splitlines()[2:]]==['lo'])
    check(any(x.startswith('tmpfs /tmp tmpfs rw,nosuid,nodev,') for x in get('/proc/mounts').splitlines()))
    check('NoNewPrivs:\t1' in get('/proc/self/status'))
    group=Path('/sys/fs/cgroup')/get('/proc/self/cgroup').split('::')[1].lstrip('/')
    for p,v in {'memory.max':'4294967296','memory.swap.max':'0','cpu.max':'200000 100000','pids.max':'256'}.items():check(get(group/p)==v)
    return group
bootstrap="""
import sys,os,runpy,socket
if os.getuid()!=1000 or [x.split(':')[0].strip() for x in open('/proc/net/dev').read().splitlines()[2:]]!=['lo'] or any(os.path.exists(p) for p in ['/mnt/c','/usr/bin/sh','/bin/sh','/run/WSL','/home/swarm','/usr/bin/curl','/dev/dxg']):raise RuntimeError('isolation')
sys.path.extend(['/app/lib','/app/lib/studio/backend'])
runpy.run_path('/app/lib/studio/backend/run.py',run_name='__main__')
"""
def launch(pw):
    args=['/usr/bin/bwrap','--unshare-user','--unshare-pid','--unshare-ipc','--unshare-uts','--unshare-cgroup','--disable-userns','--new-session','--die-with-parent','--cap-drop','ALL','--clearenv']
    for key,val in dict(HOME='/home/qa',USER='qa',LOGNAME='qa',LANG='C.UTF-8',PATH='/usr/bin',TMPDIR='/tmp',UNSLOTH_HOME='/home/qa/.unsloth',UNSLOTH_STUDIO_HOME='/home/qa/.unsloth/studio',HF_HOME='/home/qa/.cache/hf',HF_HUB_OFFLINE='1',HF_HUB_DISABLE_IMPLICIT_TOKEN='1',HF_HUB_DISABLE_TELEMETRY='1',HF_DATASETS_OFFLINE='1',TRANSFORMERS_OFFLINE='1',LLAMA_SERVER_PATH='/app/bin/llama-server',OPENBLAS_NUM_THREADS='1',OMP_NUM_THREADS='2',MKL_NUM_THREADS='1',NUMEXPR_NUM_THREADS='1',CUDA_VISIBLE_DEVICES='',PYTHONNOUSERSITE='1',PYTHONDONTWRITEBYTECODE='1',DO_NOT_TRACK='1',NO_PROXY='*',XDG_RUNTIME_DIR='/home/qa/runtime').items():
        args+=['--setenv',key,val]
    args+=['--symlink','usr/lib','/lib','--symlink','usr/lib64','/lib64','--symlink','usr/bin','/bin']
    for f in ('/usr/bin/python3','/usr/lib64','/usr/lib/python3.12','/usr/lib/x86_64-linux-gnu','/usr/share/zoneinfo'):
        args+=['--ro-bind',f,f]
    args+=['--ro-bind',str(root),'/app','--proc','/proc','--dev','/dev','--size','268435456','--tmpfs','/tmp','--size','67108864','--tmpfs','/dev/shm','--size','268435456','--tmpfs','/home/qa','--perms','0700','--dir','/home/qa/runtime','--chdir','/home/qa','--remount-ro','/','--','/usr/bin/python3','-I','-B','-S','-c',bootstrap,'--host','127.0.0.1','--port',str(port),'--no-cloudflare','--disable-tools','--password','-']
    p=subprocess.Popen(args,stdin=-1,stdout=-1,stderr=-2,env={'LANG':'C.UTF-8'})
    def drain():
        for line in iter(lambda:p.stdout.readline(2048),b''):
            s=line.decode('utf-8','replace')
            # Return only safe diagnostics, never vendor output.
            match=re.search(r"(?:ModuleNotFoundError: No module named |ImportError: cannot import name )'([a-zA-Z0-9._]+)'",s)
            if match:diagnostics.append('missing '+match[1][:64])
            match=re.search(r'([a-zA-Z]+(?:Error|Exception)):',s)
            if match:diagnostics.append(match[1][:48])
            match=re.search(r'File "(/(?:app|usr)/[a-zA-Z0-9_./-]+\.py)", line (\d+)',s)
            if match:diagnostics.append(Path(match[1]).name+':'+match[2])
            if 'bwrap:' in s:diagnostics.append('bwrap')
            if 'unrecognized arguments' in s:diagnostics.append('badarg')
            if len(diagnostics)>20:del diagnostics[:-16]
    threading.Thread(target=drain,daemon=True).start()
    p.stdin.write((pw+'\n').encode());p.stdin.close()
    return p
def api(method,path,data=None,key=None,timeout=5):
    conn=http.client.HTTPConnection('127.0.0.1',port,timeout=timeout)
    try:
        hdr={'Accept':'application/json','Content-Type':'application/json'}
        if key:hdr['Authorization']='Bearer '+key
        conn.request(method,path,json.dumps(data).encode() if data is not None else None,hdr)
        r=conn.getresponse();body=r.read(524289)
        check(len(body)<=524288)
        if r.status not in (200,201,204):
            diagnostics.append('http '+str(r.status))
            for term in ['path','security','denied','model','not found','import','llama','server','load','binary','executable','file','folder','allowed','permission','network','token','quant','offline','version','trust','context','thread','GPU','download','invalid','lease','local','root','registered']:
                if term.lower().encode() in body.lower():diagnostics.append(term)
            raise RuntimeError('status')
        return json.loads(body) if body else {}
    finally:conn.close()
def exercise(p,pw):
    global stage
    stage='startup'
    until=time.monotonic()+46
    while p.poll() is None and time.monotonic()<until:
        try:
            api('GET','/api/auth/status',timeout=2)
            break
        except (ConnectionError,TimeoutError):time.sleep(.25)
    else:raise RuntimeError('startup')
    emit('listening')
    stage='login'
    jwt=api('POST','/api/auth/login',{'username':'unsloth','password':pw})['access_token']
    stage='issue'
    issued=api('POST','/api/auth/api-keys',{'name':'isolated-qwen-qa','access':'inference','expires_in_days':1},jwt)
    key=issued['key']
    check(key.startswith('sk-unsloth-') and issued['api_key']['access']=='inference')
    kid=str(issued['api_key']['id'])
    check(re.fullmatch('[a-zA-Z0-9_-]{1,96}',kid))
    try:
        stage='catalog'
        items=api('GET','/v1/models',key=key)['data']
        emit('catalog',count=len(items),loaded=sum(x.get('loaded') is True for x in items))
        check(not any(x.get('loaded') for x in items))
        if mode!='check':run_model(jwt,key)
    finally:
        api('DELETE','/api/auth/api-keys/'+kid,key=jwt)
        emit('revoked')
EXACT=None # fixed by host
def relay(key):
    global stage
    for i,op in enumerate([b'LIST\n',b'LIST\n',b'ANSWER\n']):
        stage='bridge-'+str(i)
        line=sys.stdin.buffer.readline(20)
        if line in (b'',b'STOP\n'):return
        check(line==op)
        if i<2:
            result=api('GET','/v1/models',key=key)
            check(len(result['data'])==1)
            row=result['data'][0]
            check(row.get('loaded') is True and row['id']==EXACT['model'] and row.get('quant') in (None,'Q4_K_M') and not row.get('is_alias') and not row.get('alias_of'))
        else:
            result=api('POST','/v1/chat/completions',EXACT,key,timeout=34)
            check(len(result['choices'])==1)
            choice=result['choices'][0]
            msg=choice['message']
            check(choice['finish_reason']=='stop' and msg['role']=='assistant' and not msg.get('tool_calls') and not msg.get('function_call') and not msg.get('refusal'))
            check(0<len(msg['content'])<=2048)
        raw=json.dumps(result,separators=(',',':'))
        check(key not in raw and 'sk-unsloth-' not in raw and len(raw)<524200)
        print('{"status":"wire","value":'+raw+'}',flush=True)
def run_model(jwt,key):
    global stage
    stage='load'
    path='/app/models/'+model
    request=dict(model_path=path,max_seq_length=2048,trust_remote_code=False,load_in_4bit=False,disable_vision=True,n_parallel=1,gpu_layers=0)
    api('POST','/api/inference/load',request,jwt,timeout=55)
    try:
        stage='resident'
        resident=[x for x in api('GET','/v1/models',key=key)['data'] if x.get('loaded') is True]
        check(len(resident)==1)
        row=resident[0]
        label=row['id']
        check(re.fullmatch(r'[a-zA-Z0-9_.-]{1,90}(/[a-zA-Z0-9_.-]{1,90})?(:[a-zA-Z0-9_]+)?',label))
        check(label==model[:-5] and not row.get('is_alias') and not row.get('alias_of'))
        check(row.get('quant') in (None,'Q4_K_M'))
        emit('loaded',model=label,quant=row.get('quant'))
        if mode=='bridge':relay(key)
        if mode=='test':
            stage='recheck'
            rows=api('GET','/v1/models',key=key)['data']
            check([(x['id'],x.get('quant')) for x in rows if x.get('loaded') is True]==[(label,row.get('quant'))])
            stage='single-test'
            body=dict(model=label,messages=[dict(role='system',content='Answer only the arithmetic question with one digit.'),dict(role='user',content='What is 2 plus 3? Reply with one digit only.')],max_tokens=16,temperature=0,stream=False,enable_tools=False)
            started=time.monotonic()
            response=api('POST','/v1/chat/completions',body,key,timeout=30)
            check(len(response['choices'])==1)
            choice=response['choices'][0]
            message=choice['message']
            check(choice['finish_reason']=='stop' and message['role']=='assistant' and not message.get('tool_calls') and not message.get('function_call') and not message.get('refusal'))
            answer=message['content'].strip()
            check(0<len(answer)<=128)
            emit('single-test',request_sha256=sha(json.dumps(body).encode()),response_text_sha256=sha(answer.encode()),correct=answer=='5',elapsed_ms=round((time.monotonic()-started)*1000))
    finally:
        api('POST','/api/inference/unload',{'model_path':path},jwt,timeout=12)
        check(not any(x.get('loaded') for x in api('GET','/v1/models',key=key)['data']))
        emit('unloaded')
def main():
    global stage
    group=preflight()
    emit('ready')
    stage='archives'
    n=int.from_bytes(sys.stdin.buffer.read(4),'little')
    check(0<n<100000)
    info=json.loads(read(n,pin))
    stage_wheels(info)
    emit('runtime')
    if mode!='check':
        stage='model-pin'
        write(root/'models'/model,read(491400032,weights))
    stage='namespace'
    pw=secrets.token_urlsafe(32)+'aA8!'
    p=launch(pw)
    try:exercise(p,pw)
    finally:
        if p.poll() is None:
            p.terminate()
            try:p.wait(timeout=6)
            except subprocess.TimeoutExpired:p.kill();p.wait(timeout=3)
    emit('finished',peak=int(get(group/'memory.peak')))
try:main()
except Exception as e:
    emit('error',where=stage,line=traceback.extract_tb(e.__traceback__)[-1].lineno,reason=type(e).__name__,diag=diagnostics[-12:])
    sys.exit(1)
