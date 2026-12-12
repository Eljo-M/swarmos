# SPDX-License-Identifier: MIT
"""Acquire pinned public wheels. Default mode checks an existing local cache without network."""
from pathlib import Path
import argparse
import base64
import csv
import hashlib
import io
import json
import runpy
import stat
import urllib.request
import urllib.parse
import zipfile

cat=runpy.run_path(str(Path(__file__).with_name('catalog.py')))
require, read, fixed = cat['require'], cat['read_file'], cat['fixed']

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,*args):
        raise ValueError('Redirect refused')

def fetch(url,limit):
    parsed=urllib.parse.urlsplit(url)
    require(parsed.scheme=='https' and not parsed.query and not parsed.fragment)
    require(parsed.netloc in {'pypi.org','files.pythonhosted.org','download.pytorch.org','download-r2.pytorch.org'})
    opener=urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
    with opener.open(url, timeout=60) as r:
        data=r.read(limit+1)
        require(r.status==200 and len(data)<=limit)
        return data

def download(item):
    if item['name']=='torch':
        index=fetch('https://download.pytorch.org/whl/cpu/torch/',3000000)
        require((item['url']+'#sha256='+item['sha256']).encode() in index)
    else:
        link='https://pypi.org/pypi/'+item['name']+'/'+item['version']+'/json'
        rows=json.loads(fetch(link,8*1024*1024))['urls']
        row,=[r for r in rows if r['filename']==item['file']]
        require(not row['yanked'] and row['packagetype']=='bdist_wheel')
        require(row['size']==item['bytes'] and row['url']==item['url'] and row['digests']['sha256']==item['sha256'])
    data=fetch(item['url'],item['bytes'])
    require(len(data)==item['bytes'] and cat['digest'](data)==item['sha256'])
    return data

def audit(data,seen):
    count=0
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        rec,=[n for n in z.namelist() if n.endswith('.dist-info/RECORD') and n.count('/')==1]
        entries={k:(h,n) for k,h,n in csv.reader(io.StringIO(z.read(rec).decode()))}
        for r in z.infolist():
            if r.is_dir():continue
            n=r.filename
            require(n not in seen and not n.startswith('/') and '\\' not in n and ':' not in n)
            require(not stat.S_ISLNK(r.external_attr>>16) and not any(x in ('','.','..') for x in n.split('/')))
            seen.add(n)
            size=r.file_size
            require(0<=size<640000000)
            count+=size
            h=hashlib.sha256()
            with z.open(r) as f:
                while chunk:=f.read(2097152):
                    h.update(chunk)
            expected='sha256='+base64.urlsafe_b64encode(h.digest()).decode().rstrip('=')
            if n!=rec:require(entries[n]==(expected,str(size)))
    return count

def stage():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--cache',required=True,help='Dedicated existing directory')
    cli.add_argument('--reuse',help='Prior Studio wheel directory. Only named matching files are copied.')
    cli.add_argument('--fetch',action='store_true',help='Permit missing wheel downloads from the pinned publishers')
    args=cli.parse_args()
    cache=fixed(args.cache)
    previous=fixed(args.reuse) if args.reuse else None
    manifest=json.loads(cat['manifest']())
    require(cache.is_dir() and len(cache.parts)>1)
    require({p.name for p in cache.iterdir()}<={w['file'] for w in manifest})
    count=0
    seen=set()
    for w in manifest:
        path=cache/w['file']
        if not path.exists():
            if previous and w['folder']=='previous':
                data=read(previous/w['file'],w['bytes'],w['sha256'])
            else:
                require(args.fetch)
                data=download(w)
            with path.open('xb') as f:f.write(data)
            del data
        count+=audit(read(path,w['bytes'],w['sha256']),seen)
    require(count==905883436 and len(seen)==20005)
    print('Verified 41 archives, 20,005 files. No packages installed.')

if __name__=='__main__':
    try:stage()
    except Exception as exc:raise SystemExit('Archive check failed. '+type(exc).__name__) from None
