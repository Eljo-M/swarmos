# SPDX-License-Identifier: MIT
"""One-time, digest-pinned file staging only in a fresh dedicated /opt tree.
No installer scripts, persistent services, package database or system changes.
"""
from pathlib import Path, PurePosixPath
import hashlib, os, shutil, stat, sys, tempfile, tarfile, subprocess, zipfile, io, json

def check(v):
    if not v: raise RuntimeError('runtime staging refused')
def exact(n):
    data=sys.stdin.buffer.read(n)
    check(len(data)==n)
    return data
def safe(s):
    parts=PurePosixPath(s)
    check(not parts.is_absolute() and all(x not in ('..','') for x in parts.parts))
    return parts.as_posix()
def emit(p,data,executable=False):
    global total
    total+=len(data)
    check(total<=1024*1024*1024)
    dest=temp/safe(p)
    dest.parent.mkdir(mode=0o755,parents=True,exist_ok=True)
    with dest.open('xb') as f:
        f.write(data)
    dest.chmod(0o555 if executable else 0o444)
    lines.append((p,len(data),hashlib.sha256(data).hexdigest()))

def deb(data):
    with tempfile.TemporaryFile(dir=temp) as f:
        f.write(data);f.seek(0)
        proc=subprocess.Popen(['/usr/bin/dpkg-deb','--fsys-tarfile','-'],stdin=f,stdout=subprocess.PIPE,
              env={'LANG':'C','PATH':'/usr/bin:/bin'})
        try:
            with tarfile.open(fileobj=proc.stdout,mode='r|') as src:
                for m in src:
                    if not m.isfile():continue
                    check(0<=m.size<=500*1024*1024)
                    name=safe(m.name)
                    if name.startswith('opt/google/chrome/'):
                        rel=name.removeprefix('opt/google/chrome/')
                        if rel in ('google-chrome','xdg-settings','xdg-mime') or rel.startswith('cron/'):continue
                        emit('chrome/'+rel,src.extractfile(m).read(),rel in ('chrome','chrome_crashpad_handler'))
                    elif name.startswith('usr/lib/x86_64-linux-gnu/libasound.so.2.'):
                        emit('lib/libasound.so.2',src.extractfile(m).read())
                    elif name.startswith('usr/share/alsa/'):
                        emit(name,src.extractfile(m).read())
                    elif name.startswith('usr/share/fonts/truetype/liberation') and name.endswith('.ttf'):
                        emit('fonts/'+name.split('/')[-1],src.extractfile(m).read())
            proc.stdout.read()
            check(proc.wait(timeout=10)==0)
        finally:
            if proc.poll() is None:proc.kill();proc.wait()

def wheel(data):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        for m in z.infolist():
            if m.is_dir():continue
            name=safe(m.filename)
            if not name.startswith(('playwright/','greenlet/')):continue
            if name.startswith('greenlet/tests/'):continue
            check(not stat.S_ISLNK(m.external_attr>>16) and m.file_size<=180*1024*1024)
            emit('python/'+name,z.read(m),name=='playwright/driver/node')

check(os.geteuid()==0 and os.uname().machine=='x86_64' and sys.version_info[:2]==(3,12))
os.umask(0o022)
base=Path('/opt')
check(base.resolve()==base and base.stat().st_uid==0 and not base.stat().st_mode&0o022)
final=base/'swarmos-webseat24-5ab9d93f3a84'
check(not os.path.lexists(final))
# The pinned order is fixed by the host stage. Package contents never
# control archive names, installation destinations or executable policies.
expected=['5ab9d93f3a84a2b1d9b5f40ef0561a5f67a242c073988054654f97ba2fa98e9a',
    '502ad7fc6fa9d27a91a158ba08257a31dfab9fc26132aeb768dbc42db9c068c8',
    '6a06c3182e0299803bc51b58ba0b00ebdc675913df537a1560b3b47c4054582f',
    '065c2ab1abc9108b17d401016dc594b79750904390f095845c93bb06e1153acc',
    '1c761e39d5b665e38d99abf939781ea41d4d23a18c161683816c353d9726a143',
    '975736b002ed080d124cf81a79cb7e05cb26d6b3f5c7a7b651c0fcce70353aa1']
total=0
lines=[]
with tempfile.TemporaryDirectory(dir=base,prefix='.swarmos-webseat24-') as staging:
    temp=Path(staging)
    for i,pin in enumerate(expected):
        size=int.from_bytes(exact(4),'big')
        check(0<size<=160*1024*1024)
        data=exact(size)
        check(hashlib.sha256(data).hexdigest()==pin)
        if i<4:deb(data)
        else:wheel(data)
        del data
    check(sys.stdin.buffer.read(1)==b'')
    for name in ('chrome/chrome','chrome/chrome_crashpad_handler','lib/libasound.so.2',
                 'python/playwright/driver/node','python/greenlet/__init__.py','fonts/LiberationSans-Regular.ttf'):
        check((temp/name).is_file())
    manifest=json.dumps(sorted(lines),separators=(',',':')).encode()
    check(hashlib.sha256(manifest).hexdigest()=='a74a5d27772cf5aa06db965f8d8c70b0f750c1bfe4279168f91f51336fbd4240')
    emit('manifest.json',manifest)
    for path in temp.rglob('*'):
        if path.is_dir():path.chmod(0o555)
    temp.chmod(0o555)
    check(not os.path.lexists(final))
    os.rename(temp,final)
    print(json.dumps(dict(runtime=str(final),files=len(lines),bytes=total,manifest_sha256=hashlib.sha256(manifest).hexdigest())))
