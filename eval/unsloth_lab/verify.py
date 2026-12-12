# SPDX-License-Identifier: MIT
"""Read-only structure and digest check. No server, WSL, network, package import or model."""
from pathlib import Path, PurePosixPath
import base64
import csv
import hashlib
import io
import json
import runpy
import stat
import sys
import tarfile
import zipfile

PIN = '6eda096fdbd6c5c4cf9c9215cb68b91d1d4cd0396311e9fbebff643a563a1eba'
ROOT = Path(__file__).resolve().parent

def require(value):
    if not value:
        raise ValueError("Unexpected package structure")

def valid(name):
    return name and not name.startswith('/') and '\\' not in name and ':' not in name and '..' not in PurePosixPath(name).parts

def contents(cache,entry):
    path=cache/entry['file']
    s=path.lstat()
    require(stat.S_ISREG(s.st_mode) and s.st_nlink==1 and s.st_size==entry['bytes'])
    require(not s.st_file_attributes & (0x400 | 0x1000 | 0x40000 | 0x400000))
    data=path.read_bytes()
    require(hashlib.sha256(data).hexdigest()==entry['sha256'])
    return io.BytesIO(data)

def audit(cache):
    raw=(ROOT/'candidate.json').read_bytes()
    require(hashlib.sha256(raw).hexdigest()==PIN)
    items=json.loads(raw)
    inventory=items['wheels']+[items['llama']]
    require({p.name for p in cache.iterdir()}=={entry['file'] for entry in inventory})
    names=set()
    size=0
    for entry in items['wheels']:
        with zipfile.ZipFile(contents(cache,entry)) as archive:
            record,=[r for r in archive.infolist() if r.filename.endswith('.dist-info/RECORD')]
            rows=csv.reader(io.StringIO(archive.read(record).decode('utf-8')))
            hashes={name:(h,n) for name,h,n in rows}
            for member in archive.infolist():
                if member.is_dir(): continue
                name=member.filename
                require(valid(name) and name not in names and not stat.S_ISLNK(member.external_attr>>16))
                require(not name.endswith('.pth') and name not in {'sitecustomize.py','usercustomize.py'})
                names.add(name)
                size+=member.file_size
                require(member.file_size<=250000000 and size<940000000)
                data=archive.read(member)
                if member!=record:
                    h=base64.urlsafe_b64encode(hashlib.sha256(data).digest()).decode('ascii').rstrip('=')
                    require(hashes[name]==('sha256='+h,str(len(data))))
    regular=set()
    links={}
    with tarfile.open(mode='r:gz',fileobj=contents(cache,items['llama'])) as cpu:
        for r in cpu:
            if r.isdir():
                require(r.name=='.')
                continue
            name=r.name.removeprefix('./')
            require(valid(name) and '/' not in name and name not in regular and name not in links)
            if r.issym():
                require(valid(r.linkname) and '/' not in r.linkname)
                links[name]=r.linkname
            else:
                require(r.isreg())
                regular.add(name)
                size+=r.size
        for alias in links:
            for _ in range(len(links)):
                alias=links.get(alias,alias)
            require(alias in regular)
    require('llama-server' in regular and len(names)==17812 and size==937596565)
    return dict(manifest=PIN,archives=len(inventory),wheel_files=len(names),
                compressed_bytes=sum(x['bytes'] for x in inventory),unpacked_bytes=size)

if __name__=='__main__':
    args=runpy.run_path(str(ROOT/'scope.py'))['paths']('verify')
    try:
        print(json.dumps(audit(args.cache)))
    except Exception:
        sys.exit("Studio archives rejected. Check the manifest and isolated cache.")
