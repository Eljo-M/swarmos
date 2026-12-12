# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Check the packaged Ubuntu worker profile against independently reviewed arguments."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
import os
from pathlib import Path
import socket
import subprocess
from tempfile import TemporaryDirectory

from boundary import command
from exercise import WORKER_SHA, frames
from storage import require


def profile(directory):
    # The desktop deliberately omits the read-only history used by persistent seats.
    args = command("/home/agent/history")
    pos = args.index("/home/agent/history")
    require(args[pos-1:pos+2] == ["--ro-bind", "/home/agent/history", "/home/agent/history"],
            "review the reference mounts")
    del args[pos-1:pos+2]
    observed = (directory / "boundary.txt").read_bytes()
    require(observed.decode("ascii").split() == args[:-4], "desktop boundary drift")
    worker = (directory / "seat.py").read_bytes().replace(b"\r\n", b"\n")
    require(sha256(worker).hexdigest() == WORKER_SHA, "unreviewed desktop worker")
    return args, worker, sha256(observed).hexdigest()


def exercise(directory):
    args, worker, digest = profile(directory)

    def launch(program, *params):
        return subprocess.run(args + list(params), input=program, capture_output=True, timeout=30,
                              cwd="/tmp", env={"PATH": "/usr/bin:/bin"}, close_fds=True)

    def run(program, *params):
        result = launch(program, *params)
        require(result.returncode == 0, "guest operation failed")
        return result.stdout

    with TemporaryDirectory(dir="/tmp") as path, socket.socket() as server:
        server.bind(("127.0.0.1", 0))
        server.listen()
        port = server.getsockname()[1]
        with socket.create_connection(("127.0.0.1", port), timeout=1):
            server.accept()[0].close()
        probe = Path(__file__).with_name("probe.py").read_bytes()
        view = json.loads(run(probe, path, str(port), "disposable"))
        for name, value in view["namespaces"].items():
            require(value != os.readlink("/proc/self/ns/" + name), "shared namespace " + name)

    valid = ["Data", 8388608, 0]
    rejected = [
        ("other", [valid]), ("inventory", []), ("inventory", [valid]*33),
        ("duplicates", [["Data", True, 0]]), ("inventory", [["Data", 8388609, 0]]),
        ("duplicates", [["Data", 0, -1]]), ("duplicates", [["Data", 0, 32]]),
        ("inventory", [["../Documents", 2, 1]]), ("inventory", [["Data", -1, 0]]),
    ]
    for role, rows in rejected:
        p = launch(worker, role, json.dumps(rows))
        require(p.returncode != 0 and not p.stdout and b"Seat assertion failed" in p.stderr,
                "invalid request reached the display or failed for an unrelated reason")

    # The largest accepted selection stresses scrolling and the frame cap.
    payload = json.dumps([valid]+[["Duplicates", 8388608, 0]]*31)
    expected = {
        "inventory": ("workspace inventory\n\nfiles  32\nbytes  268435456\n\nproposed folders\n\n"
                      "data             1\nduplicates       31\n"),
        "duplicates": ("duplicate review\n\nunique files  1\nrepeat copies  31\n"
                       "repeated bytes  260046848\n\nall originals retained\n\n" +
                       "".join(f"file {i} matches file 1\n" for i in range(2, 33))),
    }
    with ThreadPoolExecutor(max_workers=2) as pool:
        jobs = {role: pool.submit(run, worker, role, payload) for role in expected}
        output = {role: job.result() for role, job in jobs.items()}
    summaries = {}
    for role, raw in output.items():
        data = frames(raw, expected[role])
        require(len(raw) <= 8 << 20 and data["frames"] <= 49, "desktop stream limit")
        summaries[role] = dict(frames=data["frames"], bytes=len(raw),
                               report_sha256=sha256(data["report"].encode()).hexdigest())
    return dict(profile_sha256=digest, worker_sha256=WORKER_SHA, denied_inputs=len(rejected),
                isolated_namespaces=len(view["namespaces"]), host_loopback_denied=True,
                history_absent=True, volumes_bounded=True, maximum_selection=summaries)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="reviewed desktop/guest directory")
    print(json.dumps(exercise(parser.parse_args().directory), sort_keys=True))
