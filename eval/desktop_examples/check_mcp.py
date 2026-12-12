# SPDX-License-Identifier: MIT
"""Offline desktop Work v1 verifier for two independent loopback MCP agents.

Run python eval/desktop_examples/check_mcp.py <stationary-run-folder> <trusted-pin.json>.
The pin is a separate JSON object with approved plan_hash, jobs, files, mcp,
returned anchor and server responses (the two JSON-RPC *result* objects, in
slot order). Supply integer-only JSON data. Optionally supply overlap, a list
of {slot, entered_ns, released_ns} recorded at the servers on one monotonic
clock. If present, both handler intervals must overlap.
Pass --algorithm ES256-TPM-PCP for independently pinned platform receipts.
The default is Ed25519-SW. Either profile requires a trusted public key.

The input is private. This script never contacts servers, prints arguments,
runs tools or reads paths from model text. Preserve the pin independently of
the run. The signatures bind client commitments. They do not attest server
identity, wall time, human approval, execution outside the client, accurate
answers, or a wire-level packet capture. Server timings are corroboration
only. A compromised device able to replace the trusted pin can forge a run.
"""
import argparse
import json
from pathlib import Path
import re
import sys

if __package__:
    from . import check_work as work
else:
    import check_work as work

require, digest = work.require, work.digest
JOB = ("role", "task", "tool", "after")
SUMMARY = ("slot", "connection", "label", "destination", "version", "tool", "arguments",
           "catalog_hash", "destination_hash", "schema_hash")
PROTOCOLS = ("2025-03-26", "2025-06-18", "2025-11-25", "2026-07-28")
STAGES = (("prepare", "prepared"), ("response", "observed"),
          ("write", "prepared"), ("readback", "verified"))
PIN = {"plan_hash", "anchor", "jobs", "files", "mcp", "responses"}
ENDPOINT = re.compile(r"http://(127\.0\.0\.1|\[::1\]):([1-9][0-9]{0,4})(/[a-zA-Z0-9_./-]*)")
INVISIBLE = re.compile(r"[\x00-\x1f\x7f-\x9f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]")


def encode(data, *, sort=True):
    """Match Rust serde_json::Value map order. Struct fields need explicit order."""
    return json.dumps(data, sort_keys=sort, separators=(",", ":"), ensure_ascii=False).encode()


def struct_record(raw, fields):
    require(type(raw) is dict and raw.keys() == set(fields), "unexpected struct fields")
    return {key: raw[key] for key in fields}


def inspect_json(value, depth=0):
    require(depth <= 64, "JSON nesting limit")
    if type(value) is int:
        require(-(2**63) <= value < 2**64, "number outside the integer profile")
    elif type(value) is list:
        for child in value:
            inspect_json(child, depth + 1)
    elif type(value) is dict:
        for child in value.values():
            inspect_json(child, depth + 1)


def projected_bytes(response, version):
    """Recreate the file from the independently observed MCP result only."""
    require(type(response) is dict and response.get("isError", False) is False
            and "inputRequests" not in response and "requestState" not in response,
            "unsuccessful or interactive tool result")
    if version == PROTOCOLS[-1] or "resultType" in response:
        require(response.get("resultType") == "complete", "incomplete MCP result")
    inspect_json(response)
    require(len(encode(response)) <= 512 * 1024, "oversized result")
    chunks = response.get("content")
    require(type(chunks) is list and len(chunks) <= 128, "invalid MCP content")
    texts = []
    for chunk in chunks:
        require(type(chunk) is dict and chunk.get("type") == "text"
                and type(chunk.get("text")) is str, "unsupported MCP content")
        texts.append(chunk["text"])
    structured = response.get("structuredContent")
    require("structuredContent" not in response or type(structured) is dict, "invalid structured result")
    require(texts or structured is not None, "empty MCP result")
    pretty = json.dumps({"text": texts, "structuredContent": structured},
                        indent=2, ensure_ascii=False, sort_keys=True)
    require(not INVISIBLE.search(pretty.replace("\n", "")), "unsafe result display")
    data = (pretty + "\n").encode()
    require(len(data) <= work.MAX_FILE, "oversized product")
    return data


def graph(plan, pin):
    require(plan["run"] == pin["anchor"]["run"] and plan["revision"] == 0, "run mismatch")
    work.binary(plan["goal_hash"], 32)
    require(len(plan["nodes"]) == 2 and all(type(pin[k]) is list and len(pin[k]) == 2
            for k in ("jobs", "files", "mcp", "responses")), "expected two MCP agents")
    commitments, apps, domains, ids, ports, labels = [], [], set(), set(), set(), set()
    for i, node in enumerate(plan["nodes"]):
        job = struct_record(pin["jobs"][i], JOB)
        summary = struct_record(pin["mcp"][i], SUMMARY)
        role, task, label = job["role"], job["task"], summary["label"]
        require(type(role) is str and re.fullmatch("[A-Za-z]{1,24}", role)
                and type(task) is str and 3 <= len(task) <= 240 and task == task.strip()
                and not INVISIBLE.search(task) and job["tool"] == "mcp" and job["after"] is None,
                "invalid independent assignment")
        require(type(summary["slot"]) is int and summary["slot"] == i
                and type(label) is str and 1 <= len(label.encode()) <= 48 and label.strip() == label
                and all(c.isalnum() or c in " ._-" for c in label)
                and type(summary["tool"]) is str
                and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}", summary["tool"])
                and summary["version"] in PROTOCOLS, "invalid binding")
        work.binary(summary["connection"], 16)
        ids.add(summary["connection"])
        labels.add(label.casefold())
        for key in ("schema_hash", "catalog_hash", "destination_hash"):
            work.binary(summary[key], 32)
        url = summary["destination"]
        match = type(url) is str and ENDPOINT.fullmatch(url)
        require(match and len(url) <= 512 and int(match[2]) <= 65535 and int(match[2]) != 80
                and "//" not in match[3] and ".." not in match[3] and "/./" not in match[3],
                "expected canonical loopback MCP endpoint")
        ports.add(match[2])
        domains.add(match[1])
        scope = digest(encode(["destination-v1", {"Http": url}]))
        require(summary["destination_hash"] == scope, "destination commitment mismatch")
        apps.append("mcp-" + scope[:32])
        args = summary["arguments"]
        require(type(args) is dict and len(encode(args)) <= 8192, "invalid tool arguments")
        inspect_json(args)
        # A nested serde_json::Value is sorted, unlike its enclosing Rust struct.
        summary["arguments"] = work.parse(encode(args))
        filename = f"{i+1:02}-{role}-mcp.json"
        require(pin["files"][i] == filename and node["agent"] == f"{role}-{i+1}"
                and node["id"] == f"task-{i+1}" and node["needs"] == []
                and len(node["actions"]) == 1, "output slot or assignment mismatch")
        call = ["desktop.work.mcp.v1", i, job, filename, summary]
        commitment = digest(encode(call, sort=False))
        require(node["actions"][0] == dict(tool="mcp", target=f"out-{i+1}", critical=True,
                arguments_hash=commitment, assertion=digest(b"new-local-file/byte-readback/v1")),
                "unapproved tool, slot, destination or arguments")
        commitments.append(commitment)
    require(len(ids) == len(ports) == len(labels) == len(set(apps)) == 2, "reused connection")
    grant = plan["grant"]
    require(grant["roots"] == ["work-" + plan["run"]] and grant["domains"] == sorted(domains)
            and grant["apps"] == sorted(apps) and grant["tools"] == ["mcp"]
            and grant["critical"] == ["external_send", "mcp", "mcp_call"]
            and grant["cost_micros"] == 0 and grant["bytes"] == work.MAX_FILE * 2
            and grant["expires_utc_ms"] > 0, "capability mismatch")
    return commitments


def replay(steps, expected):
    require(len(steps) == 10 and steps[0][:2] == ("work.approve", "prepared")
            and steps[0][2] == steps[0][3] and steps[-1][:2] == ("work.complete", "verified")
            and steps[-1][2] == steps[-1][3], "incomplete MCP evidence")
    states = [0, 0]
    current = None
    outstanding = False
    for event, status, before, after in steps[1:-1]:
        match = re.fullmatch(r"work\.([01])\.mcp\.([a-z]+)", event)
        require(match, "unexpected receipt")
        slot = int(match[1])
        index = states[slot]
        require(index < 4 and STAGES[index] == (match[2], status)
                and expected[slot][index] == after, "receipt stage or commitment mismatch")
        # In this scheduler, response observation, write and readback are a
        # single supervisor sequence. Only worker preparations can overlap.
        if index == 0:
            require(current is None, "interleaved supervisor sequence")
        elif index == 1:
            require(current is None, "overlapping supervisor sequences")
            current = slot
        else:
            require(current == slot, "wrong output slot")
            if index == 3:
                require(before == after, "readback mismatch")
                current = None
        states[slot] += 1
        outstanding |= states == [1, 1]
    require(states == [4, 4], "unfinished MCP slot")
    return outstanding


def corroboration(pin, outstanding):
    if "overlap" not in pin:
        return None
    observations = pin["overlap"]
    require(outstanding and type(observations) is list and len(observations) == 2,
            "server intervals contradict receipt order")
    for i, interval in enumerate(observations):
        require(type(interval) is dict and interval.keys() == {"slot", "entered_ns", "released_ns"}
                and all(type(x) is int for x in interval.values()) and interval["slot"] == i
                and 0 <= interval["entered_ns"] < interval["released_ns"] < 2**64,
                "invalid server interval")
    elapsed = min(t["released_ns"] for t in observations) - max(t["entered_ns"] for t in observations)
    require(elapsed > 0, "server handlers did not overlap")
    return elapsed


def verify(folder, pin_path, *, algorithm=work.SOFTWARE):
    folder = Path(folder).absolute()
    pin_path = Path(pin_path).absolute()
    work.safe_directory(folder)
    work.safe_directory(pin_path.parent)
    require(not pin_path.resolve().is_relative_to(folder.resolve()), "require a separate pin")
    schemas = work.validators()
    pin = work.parse(work.load(pin_path, 2 * 1024 * 1024))
    require(pin.keys() == PIN or pin.keys() == PIN | {"overlap"}, "unexpected pin fields")
    anchor = pin["anchor"]
    disk = work.parse(work.load(folder / "anchor.json", 2048))
    require(schemas["anchor"].is_valid(anchor) and schemas["anchor"].is_valid(disk)
            and anchor == disk, "anchor mismatch")
    raw = work.load(folder / "plan.json", 65536)
    require(digest(raw) == pin["plan_hash"], "plan mismatch")
    plan = work.parse(raw)
    require(schemas["plan"].is_valid(plan), "invalid plan")
    commitments = graph(plan, pin)
    require({entry.name for entry in folder.iterdir()} == {
        "plan.json", "anchor.json", "receipts.jsonl", *pin["files"]}, "file inventory mismatch")
    expected = []
    for i, name in enumerate(pin["files"]):
        response = pin["responses"][i]
        data = projected_bytes(response, pin["mcp"][i]["version"])
        require(work.load(folder / name, work.MAX_FILE) == data, "server output projection mismatch")
        expected.append((commitments[i], digest(encode(response)), digest(data), digest(data)))
    steps = work.records(work.load(folder / "receipts.jsonl", 1024 * 1024), pin, plan["grant"], schemas,
                         algorithm=algorithm)
    outstanding = replay(steps, expected)
    overlap = corroboration(pin, outstanding)
    return {"complete": True, "plan_hash": pin["plan_hash"], "receipts": len(steps),
            "slots": [{"call_sha256": call, "result_sha256": result, "file_sha256": file}
                      for call, result, file, _ in expected],
            "both_prepared_before_first_response": outstanding,
            "observed_handler_overlap_ns": overlap, "timings_signed": False,
            "server_effects_verified": False, "algorithm": algorithm, "hardware_attested": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder")
    parser.add_argument("pin")
    work.algorithm_arg(parser)
    args = parser.parse_args()
    try:
        result = verify(args.folder, args.pin, algorithm=args.algorithm)
    except work.Rejected as exc:
        sys.exit("Evidence rejected: " + str(exc))
    except (OSError, ValueError, RecursionError, RuntimeError, TypeError):
        sys.exit("Evidence rejected: unreadable or malformed input")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
