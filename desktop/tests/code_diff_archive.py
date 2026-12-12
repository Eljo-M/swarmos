# SPDX-License-Identifier: MIT
"""Recompute the optional immutable editor tree from Microsoft's ZIP. Nothing is extracted."""
import hashlib
import json
from pathlib import Path, PurePosixPath
import stat
import sys
import zipfile

ARCHIVE = '8c9d11299e55e46248c344542a9aa0b4943297ff06665fed4c3033b1c6e30f01'
TREE = '44cb9aec86f9e55b5f4a45399ae07d8c6ebf810cb62c9586b2faa854b8bf5b1a'
IMAGE = '5e7b5ef5514e5cbfe6011e374bc897f5f9afa7a6f4f05fadad9fc74036fc07f1'


def require(valid):
    if not valid:
        raise ValueError('Archive or file tree differs from the approved Microsoft release.')


def check(stream):
    require(hashlib.file_digest(stream, 'sha256').hexdigest() == ARCHIVE)
    stream.seek(0)
    entries = {}
    seen = set()
    size = 0
    with zipfile.ZipFile(stream) as z:
        for info in z.infolist():
            name = info.filename.rstrip('/')
            require(name and name.isascii() and not name.startswith('/'))
            require('\\' not in name and ':' not in name and not stat.S_ISLNK(info.external_attr >> 16))
            require(all(s and s not in ('.', '..') for s in name.split('/')))
            require(name.lower() not in seen)
            seen.add(name.lower())
            for p in PurePosixPath(name).parents:
                if str(p) != '.':
                    require(entries.setdefault(str(p), b'D') == b'D')
            if info.is_dir():
                require(entries.setdefault(name, b'D') == b'D')
            else:
                require(name not in entries)
                with z.open(info) as f:
                    digest = hashlib.file_digest(f, 'sha256').digest()
                if name == 'Code.exe':
                    require(digest.hex() == IMAGE)
                entries[name] = b'F' + info.file_size.to_bytes(8, 'little') + digest
                size += info.file_size

    tree = hashlib.sha256(b'SwarmOS/vscode-tree/v1\0')
    for name, value in sorted(entries.items()):
        encoded = name.encode('ascii')
        tree.update(len(encoded).to_bytes(4, 'little') + encoded + value)
    report = dict(tree=tree.hexdigest(), entries=len(entries), bytes=size,
                  longest=max(map(len, entries)), depth=max(s.count('/')+1 for s in entries))
    print(json.dumps(report))
    require('Code.exe' in entries and report['tree'] == TREE)
    require(size == 1_007_254_493 and len(entries) == 4044)


if __name__ == '__main__':
    if len(sys.argv) != 2:
        raise SystemExit('Pass the local Windows x64 VS Code 1.150.0 ZIP path.')
    with Path(sys.argv[1]).open('rb') as stream:
        check(stream)
