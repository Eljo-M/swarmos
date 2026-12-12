# SPDX-License-Identifier: MIT
"""Reconstruct the exact frozen closure from the shared Studio metadata plus five CPU dependencies."""
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
BASE = '74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db'
LOCK = '8e66bfb8a8615b8de4892ff419d5595fe53aeca6209deacb3c4448501ad7fd3d'

def require(ok):
    if not ok:
        raise ValueError('Unrecognized lab input')

def digest(data):
    return hashlib.sha256(data).hexdigest()

def pinned(path, expected):
    data = path.read_bytes()
    require(digest(data) == expected)
    return data

def manifest():
    source = json.loads(pinned(ROOT.parent/'unsloth_lab'/'candidate.json',
        '6eda096fdbd6c5c4cf9c9215cb68b91d1d4cd0396311e9fbebff643a563a1eba'))
    selection = json.loads(pinned(ROOT/'selection.json',
        'c6f7b142ddeb7609d27992c3fb8ab0607f075f6e6817eb01da768b151add1297'))
    wheels = [dict(item,folder='previous') for item in source['wheels'] if item['name'] in selection['studio']]
    wheels.extend(selection['cpu'])
    raw = (json.dumps(sorted(wheels,key=lambda item:item['name']),indent=2)+'\n').encode()
    require(len(wheels)==41 and digest(raw)==LOCK)
    return raw

def sources():
    fixture = pinned(ROOT/'cases.json','e84376c5d8ffe51e8ad024c2a13d775fc02568685b86eded7c2397dd5c65f862')
    worker = pinned(ROOT/'train.py','e4c910ad8320dfd269683dea4354c88ca93ac38592ef6fd6abea80eca7971e2b')
    worker = worker.replace(b'CASES_DIGEST',digest(fixture).encode())
    controller = pinned(ROOT/'guest.py','ff6f950693a809e4375111f20b054432ae7d66555f3427212b1b8567e860c6fe')
    controller = controller.replace(b'WORKER_DIGEST',digest(worker).encode())
    return fixture,worker,controller

def fixed(arg):
    """Reject links, cloud placeholders and nonlocal paths before reading inputs."""
    if sys.platform=='win32':
        import runpy
        selected=runpy.run_path(str(ROOT.parent/'unsloth_lab'/'scope.py'))['selected']
        return selected(arg)
    value=Path(arg).absolute()
    require('..' not in value.parts and value.resolve()==value)
    return value

def read_file(path,size,sha):
    s=path.lstat()
    require(s.st_nlink==1 and not getattr(s,'st_file_attributes',0)&(0x400|0x1000|0x40000|0x400000))
    require(path.resolve()==path and path.is_file() and s.st_size==size)
    return pinned(path,sha)

if sys.flags.optimize or not sys.flags.isolated or not sys.flags.no_site:
    raise SystemExit("Use python -I -B -S without optimization.")
if __name__=='__main__':
    sources()
    print('Frozen wheel set',digest(manifest()))
