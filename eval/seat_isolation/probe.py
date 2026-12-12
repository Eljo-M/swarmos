# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Read back a guest's prior files and measure its effective isolation."""

import errno
from hashlib import sha256
import json
import os
from pathlib import Path
import socket
import sys


def check(ok, issue):
    if not ok:
        raise RuntimeError(issue)


def inspect():
    history = Path("/home/agent/history")
    check(os.getuid() != 0 and os.getcwd() == "/home/agent/job", "unexpected uid or job")
    check(set(os.listdir("/home")) == {"agent"}, "unexpected account")
    check(not any(k in os.environ for k in ("WSL_INTEROP", "WAYLAND_DISPLAY", "DISPLAY",
                                            "SSH_AUTH_SOCK", "DBUS_SESSION_BUS_ADDRESS")),
          "inherited authority")
    for path in ("/mnt", "/run", "/sys", "/home/swarmos", "/usr/local", "/usr/lib/wsl",
                 "/dev/dxg", "/dev/dri", "/dev/kvm", "/dev/tpm0", "/tmp/.X11-unix"):
        check(not os.path.lexists(path), "unexpected guest resource")
    check(not os.path.exists(sys.argv[1]), "host path visible")
    status = dict(line.split(":", 1) for line in Path("/proc/self/status").read_text().splitlines())
    check(int(status["CapEff"], 16) == 0 and int(status["CapBnd"], 16) == 0, "capabilities retained")
    check(int(status["NoNewPrivs"]) == 1, "privilege escalation allowed")
    if sys.argv[3:] == ["disposable"]:
        check(not os.path.lexists(history), "unexpected history mount")
        check(not os.listdir("."), "unexpected workspace files")
        for path, limit in [("/tmp", 64 << 20), ("/home/agent", 16 << 20)]:
            volume = os.statvfs(path)
            check(0 < volume.f_blocks * volume.f_frsize <= limit, "unexpected volume limit")
        files = {}
    else:
        check(len(sys.argv) == 3, "invalid probe mode")
        check(os.statvfs(history).f_flag & os.ST_RDONLY, "writable history")
        try:
            with (history / "not-allowed").open("xb"):
                raise RuntimeError("history file created")
        except OSError as exc:
            check(exc.errno in (errno.EROFS, errno.EACCES), "unexpected write error")
        files = {p.name: sha256(p.read_bytes()).hexdigest() for p in history.iterdir()}
    check({name for _, name in socket.if_nameindex()} == {"lo"}, "external interface")
    with socket.socket() as connection:
        connection.settimeout(1)
        check(connection.connect_ex(("127.0.0.1", int(sys.argv[2]))) in
              (errno.ECONNREFUSED, errno.ENETUNREACH), "reached host-local listener")
    names = ["user", "mnt", "net", "pid", "ipc", "uts", "cgroup"]
    namespaces = {n: os.readlink("/proc/self/ns/" + n) for n in names}
    return dict(namespaces=namespaces, files=files)


if __name__ == "__main__":
    print(json.dumps(inspect()))
