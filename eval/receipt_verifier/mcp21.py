# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Independent mutation checks for the pinned, synthetic two-server capture."""

import argparse
from collections import Counter
from copy import deepcopy
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path

if __package__:
    from .verify import Rejected, require, unique, verify
else:
    from verify import Rejected, require, unique, verify


# The first three digests arrived separately from the files. The remaining
# digests identify unsigned metadata at the reviewed revision.
PINS = {
    "pin.json": "0a642260bc52f350619d96363886ee98635476e0b463e8a3544f15a38b493ece",
    "run/plan.json": "498928e02f9892609f486929670509db288b9af6a6ac403e32b0a6d72eb299ef",
    "run/anchor.json": "3f2077f119d333e9406b5f1926738e9617f437a33b1577840cfcac6748741a50",
    "measurement.json": "8a1864c0af2ed5647de6bc21119731d3aa6fe8021318e7ddd24efc2bd492cc60",
    "preview.json": "2105fc6f83654feddefb3acf37a503a60ba64cc0f3a01537c4e3657999c25919",
}


def digest(data):
    return sha256(data).hexdigest()


def compact(obj, *, sort=True):
    return json.dumps(obj, sort_keys=sort, ensure_ascii=False, separators=(",", ":")).encode()


def load(raw):
    return json.loads(raw, object_pairs_hook=unique)


def read(root, name):
    path = root / name
    require(not path.is_symlink() and path.is_file(), "expected an ordinary capture file")
    with path.open("rb") as stream:
        data = stream.read(65537)
    require(0 < len(data) <= 65536, "invalid capture file size")
    if name in PINS:
        require(digest(data) == PINS[name], f"unexpected bytes in {name}")
    return data


def call(slot, job, name, spec):
    # Job and connection summary are ordered structs. The reviewed fixture
    # has one argument key, so field ordering within that map is unambiguous.
    return digest(compact(["desktop.work.mcp.v1", slot, job, name, spec], sort=False))


def export(response):
    report = {"text": [entry["text"] for entry in response["content"]],
              "structuredContent": response["structuredContent"]}
    return (json.dumps(report, sort_keys=True, indent=2, ensure_ascii=False) + "\n").encode()


def challenge_signatures(lines, check):
    rejected = 0
    for index, line in enumerate(lines):
        original = load(line)
        signature = int(original["signature"], 16)
        for bit in range(512):
            changed = lines.copy()
            changed[index] = compact(original | {"signature": f"{signature ^ (1 << bit):0128x}"})
            try:
                check(b"\n".join(changed))
            except Rejected:
                rejected += 1
            else:
                raise Rejected(f"accepted signature mutation at row {index}, bit {bit}")
    return rejected


def inspect_slot(i, pin, node, rows, saved, stream, checks):
    job, spec, name = (pin[key][i] for key in ("jobs", "mcp", "files"))
    require(name == f"{i+1:02}-{job['role']}-mcp.json" and node["agent"] == f"{job['role']}-{i+1}"
            and node["id"] == f"task-{i+1}" and not node["needs"] and job["after"] is None
            and spec["slot"] == i and len(node["actions"]) == 1, "incorrect task binding")
    expected = call(i, job, name, spec)
    require(node["actions"][0] == dict(tool="mcp", target=f"out-{i+1}", critical=True,
            arguments_hash=expected, assertion=digest(b"new-local-file/byte-readback/v1")),
            "incorrect action commitment")
    response = pin["responses"][i]
    structured = response["structuredContent"]
    require(structured["batch"] == spec["arguments"]["batch"]
            and sum(structured["values"]) == structured["total"] and export(response) == saved,
            "unexpected readings or exported bytes")
    prefix = f"work.{i}.mcp."
    lane = [row for row in rows if row["tool_invocations"][0].startswith(prefix)]
    expected_steps = [("prepare", "prepared", expected),
                      ("response", "observed", digest(compact(response))),
                      ("write", "prepared", digest(saved)), ("readback", "verified", digest(saved))]
    require([(row["tool_invocations"][0][len(prefix):], row["status"], row["post_state_hash"])
             for row in lane] == expected_steps, "signed job sequence mismatch")
    require(stream["slot"] == i and stream["protocol"] == spec["version"]
            and stream["methods"].count("tools/call") == 1, "server log mismatch")

    # Change data beyond the trusted pin boundary to exercise each individual
    # commitment instead of measuring repeated failures of the outer checksum.
    peer = 1 - i
    for key, other in pin["mcp"][peer].items():
        if other != spec[key]:
            require(call(i, job, name, spec | {key: other}) != expected, "server substitution")
            checks["server_field"] += 1
    for variant in [(peer, job, name, spec), (i, pin["jobs"][peer], name, spec),
                    (i, job, pin["files"][peer], spec), (i, job, name, pin["mcp"][peer])]:
        require(call(*variant) != expected, "crossed slot or job")
        checks["slot_context"] += 1
    for j in range(len(saved)):
        changed = bytearray(saved)
        changed[j] ^= 1
        require(digest(changed) != lane[-1]["post_state_hash"], "altered export matched")
        checks["export_byte"] += 1
    for key in ("total", "values", "batch"):
        reply = deepcopy(response)
        reply["structuredContent"][key] = pin["responses"][peer]["structuredContent"][key]
        require(digest(compact(reply)) != lane[1]["post_state_hash"]
                and digest(export(reply)) != lane[-1]["post_state_hash"], "crossed server result")
        checks["result_field"] += 1
    return dict(slot=i, role=job["role"], total=structured["total"], protocol=spec["version"],
                prepared=lane[0]["seq"], observed=lane[1]["seq"], export_sha256=digest(saved))


def inspect(root):
    pin = load(read(root, "pin.json"))
    raw = read(root, "run/plan.json")
    plan = load(raw)
    anchor = load(read(root, "run/anchor.json"))
    measure = load(read(root, "measurement.json"))
    preview = load(read(root, "preview.json"))
    require(preview == {k: pin[k] for k in ("plan_hash", "jobs", "files", "mcp")}
            and anchor == pin["anchor"] and measure["pin_sha256"] == PINS["pin.json"],
            "review, server observations or anchor changed")

    def check(data):
        return verify(BytesIO(data), **anchor, work_plan=raw, plan_sha256=pin["plan_hash"],
                      policy_sha256=digest(compact(plan["grant"])))

    data = read(root, "run/receipts.jsonl")
    report = check(data)
    lines = data.splitlines()
    rows = [load(bytes.fromhex(load(line)["body"])) for line in lines]
    start, end = rows[0], rows[-1]
    require(len(rows) == 10 and all(len(row["tool_invocations"]) == 1 for row in rows)
            and start["tool_invocations"] == ["work.approve"] and start["status"] == "prepared"
            and start["pre_state_hash"] == start["post_state_hash"] == pin["plan_hash"]
            and end["tool_invocations"] == ["work.complete"] and end["status"] == "verified"
            and end["pre_state_hash"] == end["post_state_hash"], "work boundaries mismatch")
    scopes = [digest(compact(["destination-v1", {"Http": spec["destination"]}])) for spec in pin["mcp"]]
    require(len(set(scopes)) == 2 and scopes == [spec["destination_hash"] for spec in pin["mcp"]]
            and plan["grant"]["apps"] == ["mcp-" + value[:32] for value in scopes],
            "destination or application mismatch")
    checks = Counter()
    slots = [inspect_slot(i, pin, plan["nodes"][i], rows, read(root, "run/" + pin["files"][i]),
                          measure["streams"][i], checks) for i in range(2)]
    require(max(s["prepared"] for s in slots) < min(s["observed"] for s in slots),
            "expected both preparations before the first observed response")
    windows = pin["overlap"]
    overlap = min(x["released_ns"] for x in windows) - max(x["entered_ns"] for x in windows)
    require(overlap == measure["server_overlap_ns"] > 0 and measure["timings_signed"] is False,
            "invalid overlap measurement")
    checks["signature_bit"] = challenge_signatures(lines, check)
    return dict(records=report["records"], grant=report["work_grant_sha256"], slots=slots,
                checks=dict(checks), server_overlap_ns=overlap, timing_signed=False)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("fixture", type=Path, help="stationary copy of eval/desktop_examples/mcp21")
    args = cli.parse_args()
    try:
        print(json.dumps(inspect(args.fixture), sort_keys=True))
    except (Rejected, OSError, ValueError, RecursionError) as exc:
        cli.exit(1, f"Capture rejected: {exc}\n")
