# SPDX-License-Identifier: MIT
"""Fixed non-root guest supervisor. All processes belong to one transient resource unit."""
from pathlib import Path
import hashlib,json,os,socket,subprocess,sys,tempfile,time

def check(v):
    if not v:raise RuntimeError("seat supervisor invariant")
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
ROOT=Path('/opt/swarmos-webseat24-5ab9d93f3a84')
PIN='a74a5d27772cf5aa06db965f8d8c70b0f750c1bfe4279168f91f51336fbd4240'
BROWSER_POLICY="""/usr/bin/bwrap
--unshare-user --unshare-pid --unshare-ipc --unshare-net --unshare-uts --unshare-cgroup
--new-session --die-with-parent --cap-drop ALL --clearenv
--setenv PATH /usr/bin --setenv HOME /home/agent --setenv LANG C.UTF-8
--setenv DISPLAY :71 --setenv XDG_RUNTIME_DIR /home/agent/runtime
--setenv LD_LIBRARY_PATH /app/lib
--symlink usr/lib /lib --symlink usr/lib64 /lib64 --symlink usr/bin /bin
--ro-bind /usr/bin/python3 /usr/bin/python3
--ro-bind /usr/lib/x86_64-linux-gnu /usr/lib/x86_64-linux-gnu
--ro-bind /usr/lib64 /usr/lib64
--ro-bind /usr/lib/python3.12 /usr/lib/python3.12
--ro-bind /usr/share/fonts/truetype/dejavu /usr/share/fonts/truetype/dejavu
--ro-bind /etc/fonts /etc/fonts
--ro-bind /usr/share/X11 /usr/share/X11
--ro-bind ROOT /app
--ro-bind ROOT/fonts /usr/share/fonts/truetype/swarmos
--ro-bind ROOT/usr/share/alsa /usr/share/alsa
--proc /proc --dev /dev
--size 134217728 --tmpfs /tmp
--size 134217728 --tmpfs /dev/shm
--ro-bind SOCKET /tmp/.X11-unix
--size 134217728 --tmpfs /home/agent
--perms 0700 --dir /home/agent/runtime --chdir /home/agent
--remount-ro / --"""
check(os.getuid()==1000 and socket.if_nameindex()==[(1,'lo')])
group=Path('/sys/fs/cgroup') / Path('/proc/self/cgroup').read_text().strip().split('::')[1].lstrip('/')
limits={p:(group/p).read_text().strip() for p in ('memory.max','memory.swap.max','cpu.max','pids.max')}
check(limits=={'memory.max':'939524096','memory.swap.max':'0','cpu.max':'100000 100000','pids.max':'384'})
uid=Path('/').stat().st_uid
check(uid in (0,65534) and uid!=os.getuid()) # unmapped root in systemd user namespace
for d in (ROOT,ROOT.parent,ROOT/'manifest.json'):
    check(not d.is_symlink() and d.stat().st_uid==uid and not d.stat().st_mode&0o022)
manifest=ROOT/'manifest.json'
check(sha(manifest)==PIN)
expected=json.loads(manifest.read_bytes())
check(len(expected)==637)
for name,size,pin in expected:
    p=ROOT/name
    check(p.is_file() and not p.is_symlink() and p.stat().st_uid==uid and not p.stat().st_mode&0o022)
    check(p.stat().st_size==size)
    with p.open('rb') as f:check(hashlib.file_digest(f,'sha256').hexdigest()==pin)
slot=sys.argv[1]
if slot=='status':
    print('swarmos-browser-v1')
    sys.exit(0)
check(slot in ('0','1'))
allowed=sorted(os.sched_getaffinity(0))
os.sched_setaffinity(0,{allowed[int(slot)%len(allowed)]})
xpolicy=XPOLICY
browser=BROWSER_CODE
with tempfile.TemporaryDirectory(dir='/tmp',prefix='seat-') as scratch:
    name=scratch+'/.X11-unix'
    os.mkdir(name,mode=0o777)
    xpolicy=xpolicy.replace('--remount-ro /','--bind '+name+' /tmp/.X11-unix --remount-ro /')
    browser_policy=BROWSER_POLICY.replace('ROOT',str(ROOT)).replace('SOCKET',name)
    ui=subprocess.Popen(xpolicy.split()+['/usr/bin/Xvfb',':71','-screen','0','1280x1000x24','-nolisten','tcp','-noreset'],
                       stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
    try:
        for i in range(220):
            if (Path(name)/'X71').is_socket():break
            if ui.poll() is not None:raise RuntimeError('Display failed')
            time.sleep(0.01)
        check((Path(name)/'X71').is_socket())
        browser_proc=subprocess.Popen(browser_policy.split()+['/usr/bin/python3','-I','-B','-S','-c',browser,slot])
        rc=browser_proc.wait(timeout=22)
    finally:
        ui.terminate()
        try:ui.wait(timeout=2)
        except subprocess.TimeoutExpired:ui.kill();ui.wait(timeout=1)
    check(rc==0)
    mem=dict(s.split() for s in (group/'memory.events').read_text().splitlines())
    check(mem['oom']=='0' and mem['oom_kill']=='0')
    print('swarmos-browser-exit-ok',flush=True)
