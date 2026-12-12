# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Persistent report histories with a single writer and reviewed restore points."""

import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import stat
import subprocess


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def durable_write(path, data):
    # The private parent is on the same filesystem. link refuses replacement.
    temp = path.parent / (".saving-" + secrets.token_hex(16))
    with temp.open("xb") as output:
        output.write(data)
        output.flush()
        os.fsync(output.fileno())
    try:
        os.link(temp, path)
    finally:
        temp.unlink()
    sync_dir(path.parent)


def sync_dir(directory):
    fd = os.open(directory, os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def private(path):
    path.mkdir(mode=0o700, exist_ok=True)
    st = path.lstat()
    require(stat.S_ISDIR(st.st_mode) and st.st_uid == os.getuid()
            and not (st.st_mode & 0o077) and path.resolve() == path, "unsafe seat directory")


class Seat:
    """The caller controls the private base directory and the compiled helper."""

    def __init__(self, base, name, helper):
        require(os.getuid() != 0, "use a non-root Linux build account")
        require(re.fullmatch(r"[a-z][a-z0-9_-]{0,47}", name), "invalid seat name")
        self.helper = Path(helper).resolve(strict=True)
        base = Path(base).absolute()
        require(not base.is_relative_to("/mnt"), "use a private Linux volume")
        private(base)
        self.path = base / name
        private(self.path)
        self.workspace = self.path / "workspace"
        self.intent = self.path / "restore.json"
        self.lock = None
        self.timings = []

    def __enter__(self):
        require(self.lock is None, "seat already open")
        fd = os.open(self.path, os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            private(self.workspace)
            private(self.path / "snapshots")
            self.lock = fd
            self.recover()
        except BaseException:
            self.lock = None
            os.close(fd)
            raise
        return self

    def __exit__(self, *args):
        os.close(self.lock)
        self.lock = None

    def inventory(self):
        require(self.lock is not None, "missing lease")
        records = {}
        for file in self.workspace.iterdir():
            st = file.lstat()
            require(re.fullmatch("[0-9a-f]{32}[.]txt", file.name)
                    and stat.S_ISREG(st.st_mode) and st.st_uid == os.getuid()
                    and st.st_nlink == 1 and st.st_size <= 65536 and len(records) < 128,
                    "unexpected report, link or quota exceeded")
            records[file.name] = hashlib.sha256(file.read_bytes()).hexdigest()
        return records

    def _run(self, op, *roots):
        self.inventory()
        require(all(isinstance(r, str) and re.fullmatch("[a-f0-9]{64}", r) for r in roots),
                "invalid root")
        process = subprocess.run([self.helper, self.path, op, *roots],
                                 stdin=subprocess.DEVNULL, capture_output=True, timeout=15,
                                 env={"PATH": "/usr/bin:/bin"}, check=True)
        root, ns = process.stdout.decode("ascii").split()
        require(re.fullmatch("[a-f0-9]{64}", root), "invalid kernel result")
        self.timings.append({"operation": op, "ns": int(ns)})
        return root

    def capture(self):
        return self._run("capture")

    def publish(self, report, expected):
        require(self.lock is not None and not self.intent.exists(), "unavailable volume")
        require(0 < len(report) <= 65536 and len(self.inventory()) < 128, "report quota exceeded")
        require(self.capture() == expected, "workspace changed during run")
        file = self.workspace / (secrets.token_hex(16) + ".txt")
        durable_write(file, report)
        require(file.read_bytes() == report, "readback failed")
        return file.name, self.capture()

    def restore(self, expected, target):
        require(self.capture() == expected, "review conflict")
        require(isinstance(target, str) and re.fullmatch("[a-f0-9]{64}", target), "invalid target")
        self._run("verify", target)
        durable_write(self.intent, json.dumps([expected, target]).encode())
        return self.recover()

    def recover(self):
        require(self.lock is not None, "missing lease")
        if not self.intent.exists():
            return None
        expected, target = json.loads(self.intent.read_bytes())
        actual = self.capture()
        if actual != target:
            require(actual == expected, "interrupted restore conflicts with current workspace")
            actual = self._run("restore", expected, target)
        require(actual == target, "restore result mismatch")
        self.inventory()
        self.intent.unlink()
        sync_dir(self.path)
        return actual
