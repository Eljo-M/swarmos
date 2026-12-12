# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""A narrow Ubuntu x86-64 launch profile for the trusted inventory worker."""

import os
from pathlib import Path
import subprocess
import sys


def command(history):
    if os.geteuid() == 0 or not Path("/usr/bin/bwrap").is_file():
        raise RuntimeError("a non-root account with Bubblewrap is required")
    args = [
        "/usr/bin/bwrap", "--unshare-user", "--unshare-pid", "--unshare-ipc",
        "--unshare-net", "--unshare-uts", "--unshare-cgroup", "--disable-userns", "--new-session",
        "--die-with-parent", "--cap-drop", "ALL", "--clearenv",
        "--setenv", "PATH", "/usr/bin:/bin", "--setenv", "HOME", "/home/agent",
        "--setenv", "LANG", "C.UTF-8", "--setenv", "PYTHONNOUSERSITE", "1",
        "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
        "--symlink", "usr/bin", "/bin",
        # Xvfb starts the keymap compiler through /bin/sh.
        "--ro-bind", "/usr/bin/dash", "/usr/bin/sh",
    ]
    version = f"python{sys.version_info.major}.{sys.version_info.minor}"
    runtime = [
        "/usr/bin/python3", "/usr/bin/Xvfb", "/usr/bin/xkbcomp",
        "/usr/bin/xterm", "/usr/bin/nano", "/usr/lib/x86_64-linux-gnu",
        "/usr/lib64", "/usr/lib/python3", "/usr/lib/" + version,
        "/usr/share/X11", "/usr/share/terminfo", "/usr/share/fonts",
        "/etc/fonts", "/etc/X11",
    ]
    for path in runtime:
        args += ["--ro-bind", path, path]
    args += [
        "--proc", "/proc", "--dev", "/dev", "--size", "67108864", "--tmpfs", "/tmp",
        "--size", "16777216", "--tmpfs", "/home/agent",
        "--ro-bind", str(history), "/home/agent/history",
        "--dir", "/home/agent/job", "--chdir", "/home/agent/job",
        "--remount-ro", "/", "--", "/usr/bin/python3", "-I", "-B", "-",
    ]
    return args


def launch(history, program, *args):
    # No shell, host environment, agent-chosen program, network fallback or inherited handles.
    completed = subprocess.run(command(history) + list(args), input=program,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               timeout=25, env={"PATH": "/usr/bin:/bin"}, close_fds=True)
    if completed.returncode:
        raise RuntimeError("seat failed: " + completed.stderr.decode(errors="replace")[-500:])
    return completed.stdout
