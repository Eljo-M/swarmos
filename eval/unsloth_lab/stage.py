# SPDX-License-Identifier: MIT
"""Read-only public package metadata, strict local staging. No import or extraction of any candidate."""
import runpy, concurrent.futures,hashlib,io,json,os,pathlib,re,ssl,sys,time,urllib.parse,urllib.request
ROOT=pathlib.Path(__file__).resolve().parent
OUT=runpy.run_path(str(ROOT/'scope.py'))['paths']('stage').cache
def ok(cond):
    if not cond: raise ValueError('unexpected metadata')
def digest(data):
    return hashlib.sha256(data).hexdigest()
def valid(url,allowed,path):
    u=urllib.parse.urlsplit(url)
    ok(u.scheme=='https' and u.netloc in allowed and u.path.startswith(path) and '..' not in u.path and not u.fragment)
    ok(not u.query or u.netloc=='release-assets.githubusercontent.com')
class Checked(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,req,fp,code,msg,headers,newurl):
        valid(req.full_url,{'github.com'},'/unslothai/llama.cpp/releases/download/b13146-mix-b2e591c/')
        valid(newurl,{'release-assets.githubusercontent.com'},'/github-production-release-asset/')
        return super().redirect_request(req,fp,code,msg,headers,newurl)
context=ssl.create_default_context()
def fetch(url,n):
    for attempt in range(3):
        try:
            opener=urllib.request.build_opener(urllib.request.ProxyHandler({}),Checked(),urllib.request.HTTPSHandler(context=context))
            req=urllib.request.Request(url,headers={'User-Agent':'SwarmOS-offline-package-validation/1.0','Accept-Encoding':'identity'})
            with opener.open(req,timeout=35) as f:
                ok(f.status==200 and f.headers.get('Content-Encoding','identity')=='identity')
                b=f.read(n+1)
                ok(len(b)<=n)
                return b
        except (OSError,ValueError):
            if attempt==2: raise ValueError('public metadata or bytes unavailable') from None
            time.sleep(1+attempt)
def official(entry):
    name=entry['name']
    version=entry['version']
    ok(re.fullmatch('[a-z0-9-]+',name) and re.fullmatch('[a-zA-Z0-9.]+',version))
    valid(entry['url'],{'files.pythonhosted.org'},'/packages/')
    r=json.loads(fetch('https://pypi.org/pypi/'+name+'/'+version+'/json',8*1024*1024))
    matches=[x for x in r['urls'] if x['filename']==entry['file']]
    ok(len(matches)==1)
    u=matches[0]
    ok(not u['yanked'] and u['packagetype']=='bdist_wheel')
    ok(entry['url']==u['url'] and u['size']==entry['bytes'] and u['digests']['sha256']==entry['sha256'])
def check_cpu(e):
    url='https://api.github.com/repos/unslothai/llama.cpp/releases/tags/b13146-mix-b2e591c'
    release=json.loads(fetch(url,2*1024*1024))
    ok(release['tag_name']=='b13146-mix-b2e591c' and not release['draft'])
    assets={x['name']:x for x in release['assets']}
    prefix='/unslothai/llama.cpp/releases/download/b13146-mix-b2e591c/'
    check=assets[e['file']]
    ok(check['digest']=='sha256:'+e['sha256'] and check['size']==e['bytes'] and check['browser_download_url']==e['url'])
    valid(e['url'],{'github.com'},prefix)
    for name,d in [('llama-prebuilt-manifest.json','cbb23fc63b87a4026baea2f488b86866fab9d68e5588ef100ddb460042162813'),
                   ('llama-prebuilt-sha256.json','4583c36e6113d4e8bfce8a761a50b9c494fe1888345c28a0ca0e0da3c93b01c0')]:
        a=assets[name]; ok(a['digest']=='sha256:'+d)
        url=a['browser_download_url']; valid(url,{'github.com'},prefix)
        payload=fetch(url,99999); ok(digest(payload)==d)
        obj=json.loads(payload)
        if 'sha256' in name:
            row=next(v[e['file']] for v in obj.values() if isinstance(v,dict) and e['file'] in v) if not e['file'] in obj else obj[e['file']]
            ok(row['sha256']==e['sha256'] and row['source_commit']==e['commit'])
        else:
            ok(obj['source_commit']==e['commit'] and any(x['asset_name']==e['file'] and x['install_kind']=='linux-cpu' for x in obj['artifacts']))
def stage(e):
    fn=e['file']
    ok(re.fullmatch(r'[a-zA-Z0-9+_.-]+(?:\.whl|\.tar\.gz)',fn) and e['url'].endswith('/'+fn))
    ok(0<e['bytes']<=60000000 and re.fullmatch('[a-f0-9]{64}',e['sha256']))
    if 'name' in e: official(e)
    else: check_cpu(e)
    path=OUT/fn
    ok(not path.is_symlink() and path.resolve().parent==OUT)
    if path.exists():ok(not path.lstat().st_file_attributes & (0x400 | 0x1000 | 0x40000 | 0x400000))
    if path.exists():
        ok(path.is_file() and path.stat().st_nlink==1 and path.stat().st_size==e['bytes'] and digest(path.read_bytes())==e['sha256'])
    else:
        payload=fetch(e['url'],e['bytes'])
        ok(len(payload)==e['bytes'] and digest(payload)==e['sha256'])
        with path.open('xb') as f: f.write(payload)
        ok(digest(path.read_bytes())==e['sha256'])
    return e['bytes']
raw=(ROOT/'candidate.json').read_bytes()
ok(digest(raw)=='6eda096fdbd6c5c4cf9c9215cb68b91d1d4cd0396311e9fbebff643a563a1eba')
data=json.loads(raw)
items=[data['llama']]+data['wheels']
ok(OUT.is_dir() and OUT.resolve()==OUT and not OUT.is_junction())
ok({p.name for p in OUT.iterdir()} <= {e['file'] for e in items})
failed=[]; n=0
with concurrent.futures.ThreadPoolExecutor(4) as pool:
    pending={pool.submit(stage,e):e['file'] for e in items}
    for future in concurrent.futures.as_completed(pending):
        try:
            n+=future.result()
        except Exception as exc:
            frame=exc.__traceback__
            while frame.tb_next: frame=frame.tb_next
            print('REJECTED',pending[future],type(exc).__name__,frame.tb_lineno,flush=True)
            failed.append(pending[future])
print('Verified',len(items)-len(failed),'files',n,'bytes')
sys.exit(1 if failed else 0)
