import sys,os,hashlib,json,io,zipfile,stat,subprocess,traceback
from pathlib import Path
pin='8e66bfb8a8615b8de4892ff419d5595fe53aeca6209deacb3c4448501ad7fd3d'
model='Qwen2.5-0.5B-Instruct-Q4_K_M.gguf'
weights='74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db'
root=Path('/tmp/qa')
mode=sys.argv[1]
def say(stage,**kwargs):print(json.dumps(dict(stage=stage,**kwargs)),flush=True)
def read(n,h):
    b=sys.stdin.buffer.read(n);assert len(b)==n and hashlib.sha256(b).hexdigest()==h;return b
def block(pin):
    n=int.from_bytes(sys.stdin.buffer.read(4),'little')
    assert 0<n<=100000
    return read(n,pin)
def write(file,b):
    file.parent.mkdir(parents=True,exist_ok=True)
    with file.open('xb') as f:f.write(b)
    file.chmod(0o444)
def install(w):
    with zipfile.ZipFile(io.BytesIO(read(w['bytes'],w['sha256']))) as z:
        for item in z.infolist():
            n=item.filename
            if item.is_dir() or '.data/scripts/' in n or n.startswith('torch/bin/') and n!='torch/bin/torch_shm_manager' or n.endswith(('.pt','.pkl','.bin','.pth','sitecustomize.py','usercustomize.py')):continue
            assert not stat.S_ISLNK(item.external_attr>>16) and not n.startswith('/') and not any(x in ('..','','.') for x in n.split('/'))
            path=root/'site'/n
            path.parent.mkdir(parents=True,exist_ok=True)
            with path.open('xb') as f,z.open(item) as i:
                while b:=i.read(2097152):f.write(b)
            path.chmod(0o444)
def control():
    assert mode=='evaluate' and os.getuid()==1000
    assert [x.split(':')[0].strip() for x in Path('/proc/net/dev').read_text().strip().splitlines()[2:]]==['lo']
    assert any(x.startswith('tmpfs /tmp tmpfs rw,nosuid,nodev,') for x in Path('/proc/mounts').read_text().splitlines())
    group=Path('/sys/fs/cgroup')/Path('/proc/self/cgroup').read_text().strip().split('::')[1].lstrip('/')
    for p,v in {'memory.max':'8589934592','memory.swap.max':'0','cpu.max':'200000 100000','pids.max':'128'}.items():assert (group/p).read_text().strip()==v
    assert int(Path('/proc/meminfo').read_text().split('MemAvailable:')[1].split()[0])>9100000
    say('ready')
    wheels=json.loads(block(pin));worker=block('WORKER_DIGEST');write(root/'evaluate.py',worker)
    test_pin=worker.split(b"fixture_pin='",1)[1].split(b"'",1)[0].decode()
    write(root/'cases.json',block(test_pin))
    for w in wheels:install(w)
    say('runtime')
    write(root/'base'/model,read(491400032,weights))
    write(root/'adapter'/'adapter_config.json',read(1104,'89b45d60f0ed7402781ec7437ba146ce3518da19933b2c07bce04ff3619ab2f4'))
    write(root/'adapter'/'adapter_model.safetensors',read(92448,'d84879a0e6a053d4c6ba8bea2c5cc4bf3c1613370bd9faab74c095bb43771bb6'))
    assert not sys.stdin.buffer.read(1)
    args=['/usr/bin/bwrap','--unshare-user','--unshare-pid','--unshare-ipc','--unshare-uts','--unshare-cgroup','--disable-userns','--new-session','--die-with-parent','--cap-drop','ALL','--clearenv']
    for key,val in dict(HOME='/home/qa',USER='qa',LOGNAME='qa',LANG='C.UTF-8',PATH='/usr/bin',TMPDIR='/tmp',HF_HOME='/home/qa/.cache/hf',HF_HUB_OFFLINE='1',HF_HUB_DISABLE_IMPLICIT_TOKEN='1',HF_HUB_DISABLE_TELEMETRY='1',HF_DATASETS_OFFLINE='1',TRANSFORMERS_OFFLINE='1',OPENBLAS_NUM_THREADS='1',OMP_NUM_THREADS='2',MKL_NUM_THREADS='2',TOKENIZERS_PARALLELISM='false',CUDA_VISIBLE_DEVICES='',PYTHONNOUSERSITE='1',PYTHONDONTWRITEBYTECODE='1',DO_NOT_TRACK='1',NO_PROXY='*',TORCH_FORCE_WEIGHTS_ONLY_LOAD='1').items():args+=['--setenv',key,val]
    args+=['--symlink','usr/lib','/lib','--symlink','usr/lib64','/lib64','--symlink','usr/bin','/bin']
    for f in ('/usr/bin/python3','/usr/lib64','/usr/lib/python3.12','/usr/lib/x86_64-linux-gnu','/usr/share/zoneinfo'):args+=['--ro-bind',f,f]
    args+=['--ro-bind',str(root),'/app','--proc','/proc','--dev','/dev','--size','268435456','--tmpfs','/tmp','--size','67108864','--tmpfs','/dev/shm','--size','268435456','--tmpfs','/home/qa','--chdir','/home/qa','--remount-ro','/','--','/usr/bin/python3','-I','-B','-S','/app/evaluate.py',mode]
    p=subprocess.run(args,env={'LANG':'C.UTF-8'},stdin=-3,stderr=-3)
    assert p.returncode==0
    say('finished',peak=int((group/'memory.peak').read_text().strip()))
try:control()
except Exception as e:
    say('error',where='controller',kind=type(e).__name__,line=traceback.extract_tb(e.__traceback__)[-1].lineno)
    sys.exit(1)
