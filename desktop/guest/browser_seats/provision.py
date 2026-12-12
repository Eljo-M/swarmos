# SPDX-License-Identifier: MIT
"""Verify the six pre-staged packages. Pass --install for a new guest runtime.

Use this only with an independently verified checkout. No network access or
package maintainer scripts. See desktop/BROWSER_SEATS.md.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import stat
import subprocess
import sys

PACKAGES = [
    ("google-chrome-stable_159.0.8154.58-1_amd64.deb",151925020,
     "5ab9d93f3a84a2b1d9b5f40ef0561a5f67a242c073988054654f97ba2fa98e9a"),
    ("libasound2-data_1.2.11-1ubuntu0.6_all.deb",21812,
     "502ad7fc6fa9d27a91a158ba08257a31dfab9fc26132aeb768dbc42db9c068c8"),
    ("libasound2t64_1.2.11-1ubuntu0.6_amd64.deb",397330,
     "6a06c3182e0299803bc51b58ba0b00ebdc675913df537a1560b3b47c4054582f"),
    ("fonts-liberation_2.1.5-3_all.deb",1603290,
     "065c2ab1abc9108b17d401016dc594b79750904390f095845c93bb06e1153acc"),
    ("playwright-1.66.0-py3-none-manylinux1_x86_64.whl",54498368,
     "1c761e39d5b665e38d99abf939781ea41d4d23a18c161683816c353d9726a143"),
    ("greenlet-3.5.6-cp312-cp312-manylinux_2_24_x86_64.manylinux_2_28_x86_64.whl",621404,
     "975736b002ed080d124cf81a79cb7e05cb26d6b3f5c7a7b651c0fcce70353aa1"),
]
MANIFEST = "a74a5d27772cf5aa06db965f8d8c70b0f750c1bfe4279168f91f51336fbd4240"


def require(condition):
    if not condition:
        raise RuntimeError("Unexpected guest, package, installer inputs or runtime manifest")


def verify(root, installing):
    require(not os.fspath(root).startswith(("//","\\\\")))
    root = root.absolute()
    require(not root.drive.startswith("\\\\") and ".." not in root.parts)
    for directory in (*reversed(root.parents), root):
        s = directory.lstat()
        require(stat.S_ISDIR(s.st_mode) and not getattr(s,"st_file_attributes",0) & 0x541400)
    payload = bytearray()
    for name,size,pin in PACKAGES:
        file = root / name
        s = file.lstat()
        require(stat.S_ISREG(s.st_mode) and s.st_size == size and not getattr(s,"st_file_attributes",0) & 0x541400)
        with file.open("rb") as f:
            require(os.path.samestat(s,os.fstat(f.fileno())))
            data = f.read(size+1)
        require(len(data)==size and sha256(data).hexdigest()==pin)
        if installing:
            payload.extend(size.to_bytes(4,"big"))
            payload.extend(data)
    return payload


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("packages",type=Path)
    cli.add_argument("--install",action="store_true",help="Create the dedicated /opt runtime as guest root once.")
    args = cli.parse_args()
    payload = verify(args.packages,args.install)
    print("Six package digests verified.")
    if not args.install:
        return
    require(sys.platform=="win32")
    import ctypes
    directory = ctypes.create_unicode_buffer(512)
    n = ctypes.WinDLL("kernel32.dll",winmode=0x800).GetSystemWindowsDirectoryW(directory,len(directory))
    require(0<n<len(directory))
    wsl = Path(directory.value)/"System32"/"wsl.exe"
    env = {k:v for k,v in os.environ.items() if k.upper()!="WSLENV"}
    code = Path(__file__).resolve().with_name("stage_runtime.py").read_text(encoding="utf8")
    cmd = [str(wsl),"-d","SwarmOS-L2","-u","root","--cd","/opt","--exec",
           "/usr/bin/python3","-I","-B","-S","-c",code]
    r = subprocess.run(cmd,input=payload,capture_output=True,env=env,timeout=120,creationflags=subprocess.CREATE_NO_WINDOW)
    require(r.returncode==0)
    result = json.loads(r.stdout)
    require(result["manifest_sha256"]==MANIFEST and result["files"]==638)
    print("New read-only SwarmOS-L2 browser package verified and installed.")


if __name__=="__main__":
    main()
