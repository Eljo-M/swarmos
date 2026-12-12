# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Run two pinned seat clients and test persistent volume behavior in a disposable tree."""

import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import socket
from tempfile import TemporaryDirectory

from PIL import Image

from boundary import launch
from storage import Seat, durable_write, require


WORKER_SHA = "2d2462da88469700c4fe1f40030c035b911882828b8f41bfd3161563e9677588"
ROWS = [["Documents", 4, 0], ["Duplicates", 4, 0], ["Data", 4, 1]]
ANSWERS = {
    "inventory": ("workspace inventory\n\nfiles  3\nbytes  12\n\nproposed folders\n\n"
                  "data             1\ndocuments        1\nduplicates       1\n"),
    "duplicates": ("duplicate review\n\nunique files  2\nrepeat copies  1\nrepeated bytes  4\n\n"
                   "all originals retained\n\nfile 2 matches file 1\n"),
}


def frames(raw, expected):
    events = [json.loads(line) for line in raw.splitlines()]
    require(len(events) >= 5, "missing frames")
    require([e["op"] for e in events] ==
            ["focus", "click"] + ["type"] * (len(events)-4) + ["write", "verified"],
            "incomplete action sequence")
    require((events[1]["x"], events[1]["y"]) == (4, 37), "pointer mismatch")
    require("".join(e["keys"] for e in events[2:-2]) + "\n" == expected, "unexpected keys")
    require(events[-1]["result"] == expected, "unexpected editor readback")
    previous = 0
    for event in events:
        require(event["surface"] == events[0]["surface"] and event["us"] > previous,
                "surface or clock changed")
        previous = event["us"]
        data = base64.b64decode(event["png"], validate=True)
        require(sha256(data).hexdigest() == event["digest"], "bad frame digest")
        with Image.open(io.BytesIO(data)) as image:
            require(image.format == "PNG" and image.size == (648, 360), "invalid display mode")
            image.verify()
    require(events[-1]["digest"] != events[0]["digest"], "no visual change")
    return dict(first_us=events[0]["us"], last_us=previous, frames=len(events),
                final_frame=events[-1]["digest"], report=events[-1]["result"])


def denied(call, error):
    try:
        call()
    except error:
        return
    raise RuntimeError("expected rejection")


def inspect(seat, listener):
    program = Path(__file__).with_name("probe.py").read_bytes()
    view = json.loads(launch(seat.workspace, program, str(seat.path.parent),
                             str(listener.getsockname()[1])))
    require(view["files"] == seat.inventory(), "guest history mismatch")
    for name, value in view["namespaces"].items():
        require(value != os.readlink("/proc/self/ns/" + name), "shared namespace " + name)
    return view


def run_one(role, directory, helper, client, listener):
    with Seat(directory, role, helper) as seat:
        denied(lambda: Seat(directory, role, helper).__enter__(), BlockingIOError)
        before = seat.capture()
        inspect(seat, listener)
        stdout = launch(seat.workspace, client, role, json.dumps(ROWS))
        result = frames(stdout, ANSWERS[role])
        content = result["report"].encode()
        name, after = seat.publish(content, before)
        require(before != after, "new state expected")
        result["report_sha256"] = sha256(content).hexdigest()
        result["initial"] = before
        result["committed"] = after
        result["timings"] = seat.timings
        return name, result


def reopen(role, directory, helper, listener, name, result):
    before, after = result["initial"], result["committed"]
    with Seat(directory, role, helper) as seat:
        view = inspect(seat, listener)
        require(view["files"] == {name: result["report_sha256"]}, "unexpected sibling file")
        require(seat.capture() == after, "restart changed report")
        # Emulate an external edit after review, keeping both size and mtime.
        file = seat.workspace / name
        metadata = file.stat()
        saved = file.read_bytes()
        edit = bytes([saved[0] ^ 1]) + saved[1:]
        file.write_bytes(edit)
        os.utime(file, ns=(metadata.st_atime_ns, metadata.st_mtime_ns))
        denied(lambda: seat.restore(after, before), RuntimeError)
        require(file.read_bytes() == edit and not seat.intent.exists(), "lost external edit")
        changed = seat.capture()
        require(seat.restore(changed, after) == after, "reviewed restore failed")
        # Interrupt after intent durability, before kernel exchange.
        durable_write(seat.intent, json.dumps([after, before]).encode())
        result["timings"].extend(seat.timings)

    with Seat(directory, role, helper) as seat:
        require(not seat.inventory() and seat.capture() == before, "recovery missed")
        # Interrupt after kernel exchange, before clearing intent.
        durable_write(seat.intent, json.dumps([before, after]).encode())
        seat._run("restore", before, after)
        result["timings"].extend(seat.timings)

    with Seat(directory, role, helper) as seat:
        require(not seat.intent.exists() and seat.capture() == after, "restore replay failure")
        require(inspect(seat, listener)["files"] == view["files"], "guest restart failure")
        result["timings"].extend(seat.timings)
    return dict(reopen=True, conflict_preserved=True, other_volume_absent=True,
                intent_boundary_checks=2, host_listener_denied=True, namespaces=len(view["namespaces"]))


def test_pair(helper, worker):
    client = worker.read_bytes()
    require(sha256(client).hexdigest() == WORKER_SHA, "review changed worker before repinning")
    with TemporaryDirectory() as tmp, socket.socket() as listener:
        directory = Path(tmp)
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        with ThreadPoolExecutor(2) as pool:
            futures = {role: pool.submit(run_one, role, directory, helper, client, listener)
                       for role in ANSWERS}
            reports = {role: future.result() for role, future in futures.items()}
        overlap = (min(r["last_us"] for _, r in reports.values())
                   - max(r["first_us"] for _, r in reports.values()))
        require(overlap > 0, "no concurrent editor frames")
        require(len({r["final_frame"] for _, r in reports.values()}) == 2, "identical final frames")
        for role, (name, result) in reports.items():
            result["checks"] = reopen(role, directory, helper, listener, name, result)
        return dict(kernel=os.uname().release, worker_sha256=WORKER_SHA,
                    overlap_us=overlap, roles={r: row for r, (_, row) in reports.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("volume", type=Path)
    parser.add_argument("worker", type=Path)
    args = parser.parse_args()
    print(json.dumps(test_pair(args.volume, args.worker), indent=2))
