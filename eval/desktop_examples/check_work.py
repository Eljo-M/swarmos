# SPDX-License-Identifier: MIT
"""Check a desktop Work v1 run against an independently captured pin.

Run python eval/desktop_examples/check_work.py <folder> <pin.json> from a
trusted checkout with cryptography and jsonschema installed. The external
pin contains exactly the approved Preview.plan_hash, Preview.files and the
returned Done.anchor under keys plan_hash, files and anchor. Do not derive it
from the folder under test. Verify a stationary local copy. Files are never
executed. Exit 0 means complete, 2 means a valid partial run, 1 means rejected.

The default profile is Ed25519-SW. Pass --algorithm ES256-TPM-PCP only
when the independent signing policy specifies the P-256 profile.
Verification binds the graph, signed receipts and current bytes.
It cannot establish answer accuracy, model identity, hardware attestation,
historical grant timing or the contents of unpublished argument commitments.
"""
import argparse
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import re
import stat
import sys

from jsonschema import Draft202012Validator

EVAL = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(EVAL))
from receipt_verifier.verify import Rejected, binary, require, signature_checker, unique, verify as verify_receipts

SOFTWARE = "Ed25519-SW"
ALGORITHMS = (SOFTWARE, "ES256-TPM-PCP")


def algorithm_arg(parser):
    parser.add_argument("--algorithm", choices=ALGORITHMS, default=SOFTWARE,
                        help="Pin the signing profile independently. Signature verification cannot establish hardware attestation.")


def pinned_checker(algorithm, public_key):
    """Use the caller's policy, never an envelope's advertised algorithm."""
    require(type(algorithm) is str and algorithm in ALGORITHMS, "unsupported signing profile")
    return signature_checker(algorithm, public_key)

# Locked v1 schema digests. Resolve only bundled files, never a URL from a run.
SCHEMAS = {
    "anchor": "3bb47ac80b8452ae86a7f1db8633c2275d17705f7849e214c7576ee46ce2a7dc",
    "envelope": "8664d9fda7d6cbed0e680e659e5f39971e4de5513431a6f634249691df5bc4e3",
    "receipt": "0a22a46f00e5cbe6b3e25f46365cfdc52219a276bfe959bc9e5b563be06f0990",
    "plan": "5a3535a45a96da046973ba0dd928250271728d0bb7dafb23ffd26a318c7e3161",
}
EXTENSIONS = {
    "report": ("md",), "checklist": ("md",), "page": ("html",), "mail": ("eml",),
    "inspect": ("txt",), "table": ("tsv",),
    "edit": "rs go ts tsx jsx cpp c h cs json toml css md txt yaml yml java kt swift sql".split(),
}
MODEL_TOOLS = {"report", "checklist", "page", "mail"}
MAX_FILE = 256 * 1024


def digest(data):
    return sha256(data).hexdigest()


def invalid_number(_):
    raise Rejected("nonintegral numeric field")


def parse(data):
    try:
        value = json.loads(data.decode("utf-8"), object_pairs_hook=unique,
                           parse_constant=invalid_number, parse_float=invalid_number)
    except (ValueError, RecursionError) as exc:
        raise Rejected("invalid JSON or duplicate field") from exc
    require(isinstance(value, dict), "expected JSON object")
    return value


def validators():
    schemas = {}
    for name, pin in SCHEMAS.items():
        data = (EVAL.parent / "protocols" / "v1" / (name + ".schema.json")).read_bytes()
        require(digest(data) == pin, "protocol schema lock mismatch")
        schemas[name] = Draft202012Validator(parse(data))
    return schemas


def safe_directory(folder):
    for part in reversed((folder, *folder.parents)):
        info = part.lstat()
        require(stat.S_ISDIR(info.st_mode) and
                not getattr(info, "st_file_attributes", 0) & 0x541400, "unsafe directory")


def load(path, budget):
    before = path.lstat()
    require(stat.S_ISREG(before.st_mode) and not getattr(before, "st_file_attributes", 0) & 0x541400,
            "unsafe file")
    require(before.st_size <= budget, "file size limit")
    with path.open("rb") as f:
        require(os.path.samestat(before, os.fstat(f.fileno())), "file changed before read")
        data = f.read(budget + 1)
    require(len(data) == before.st_size, "file size changed during read")
    return data


def graph(plan, anchor, files):
    nodes = plan["nodes"]
    require(plan["run"] == anchor["run"] and plan["revision"] == 0, "wrong run or revision")
    binary(plan["goal_hash"], 32)
    require(isinstance(files, list) and 1 <= len(nodes) == len(files) <= 6, "invalid task count")
    tools, needs = [], []
    for k, (node, name) in enumerate(zip(nodes, files), 1):
        role = re.fullmatch(r"([a-zA-Z]{1,24})-" + str(k), node["agent"])
        require(role and node["id"] == f"task-{k}" and len(node["actions"]) == 1,
                "wrong task or agent")
        prior = {f"task-{j}": j-1 for j in range(1, k)}
        deps = node["needs"]
        require(len(deps) <= 1 and all(v in prior for v in deps), "invalid dependency")
        needs.append([prior[v] for v in deps])
        action, = node["actions"]
        binary(action["arguments_hash"], 32)
        tool = action["tool"]
        require(tool in EXTENSIONS and (tool in MODEL_TOOLS or tool not in tools),
                "unavailable or duplicate tool")
        require(action["target"] == f"out-{k}" and not action["critical"] and
                action["assertion"] == digest(b"new-local-file/byte-readback/v1"), "wrong assertion")
        require(name in [f"{k:02}-{role[1]}-{tool}.{ext}" for ext in EXTENSIONS[tool]],
                "file assignment mismatch")
        tools.append(tool)
    grant = plan["grant"]
    modeled = bool(set(tools) & MODEL_TOOLS)
    require(grant["roots"] == ["work-" + anchor["run"]] and grant["tools"] == sorted(set(tools))
            and not grant["critical"] and grant["bytes"] == MAX_FILE * len(nodes)
            and grant["cost_micros"] == 0 and grant["expires_utc_ms"] > 0
            and grant["apps"] == (["configured-model"] if modeled else [])
            and (not grant["domains"] or modeled and grant["domains"] == ["127.0.0.1"]),
            "wrong grant")
    return tools, needs


def records(raw, pin, grant, schemas, *, algorithm=SOFTWARE):
    anchor = pin["anchor"]
    require(raw.endswith(b"\n") and raw.count(b"\n") == anchor["count"] <= 26,
            "receipt count mismatch")
    # Use the same signed byte stream for cryptographic and semantic checks.
    pinned_checker(algorithm, anchor["public_key"])
    chain = verify_receipts(BytesIO(raw), algorithm=algorithm, **anchor)
    require(chain["plan_hash"] == chain["initial_state"] == pin["plan_hash"],
            "chain differs from approved plan")
    policy = digest(json.dumps(grant, separators=(",", ":"), ensure_ascii=False).encode())
    steps = []
    for line in raw[:-1].split(b"\n"):
        require(0 < len(line) <= 35000, "invalid receipt size")
        envelope = parse(line)
        require(schemas["envelope"].is_valid(envelope), "invalid envelope")
        body = parse(bytes.fromhex(envelope["body"]))
        require(schemas["receipt"].is_valid(body), "invalid receipt")
        require(body["policy_proof"] == policy and body["rollback_pointer"] == "none"
                and len(body["tool_invocations"]) == 1, "receipt policy mismatch")
        steps.append((body["tool_invocations"][0], body["status"],
                      body["pre_state_hash"], body["post_state_hash"]))
    return steps


def replay(steps, tools, needs):
    require(len(steps) >= 3 and steps[0][:2] == ("work.approve", "prepared")
            and steps[0][2] == steps[0][3], "missing approval")
    states = ["new"] * len(tools)
    pending, saved = {}, {}
    for event, status, pre, post in steps[1:-1]:
        match = re.fullmatch(r"work\.([0-5])\.(?:([a-z]+)\.)?([a-z]+)", event)
        require(match, "unknown work event")
        slot, tool, stage = int(match[1]), match[2], match[3]
        require(slot < len(tools), "unassigned slot")
        # Agents can overlap. The supervisor serializes intent and readback.
        require(not pending or (slot in pending and stage in ("stop", "readback")),
                "unresolved write intent")
        old = states[slot]
        if stage == "blocked":
            require(not tool and old == "new" and status == "blocked" and pre == post, "invalid block")
        else:
            require(tool == tools[slot], "tool mismatch")
            if stage == "prepare":
                require(old == "new" and status == "prepared"
                        and all(states[j] == "readback" for j in needs[slot]), "premature start")
            elif stage == "draft":
                require(tool in MODEL_TOOLS and old == "prepare" and status == "observed",
                        "unexpected draft")
            elif stage == "write":
                require(old == ("draft" if tool in MODEL_TOOLS else "prepare")
                        and status == "prepared", "unapproved write")
                pending[slot] = post
            elif stage == "readback":
                require(old == "write" and status == "verified" and pre == post == pending.pop(slot),
                        "invalid readback")
                saved[slot] = post
            elif stage == "stop":
                require(old in ("prepare", "draft", "write") and status == "failed"
                        and pre == post, "invalid failure")
                pending.pop(slot, None)
            else:
                raise Rejected("unexpected stage")
        states[slot] = stage
    require(all(s in ("readback", "blocked", "stop") for s in states), "unfinished task")
    complete = len(saved) == len(tools)
    terminal = ("work.complete", "verified") if complete else ("work.partial", "failed")
    require(steps[-1][:2] == terminal and steps[-1][2] == steps[-1][3], "incorrect completion claim")
    return complete, saved


def verify(folder, pin_path, *, algorithm=SOFTWARE):
    folder = Path(folder).absolute()
    pin_path = Path(pin_path).absolute()
    safe_directory(folder)
    safe_directory(pin_path.parent)
    require(not pin_path.resolve().is_relative_to(folder.resolve()), "require a separate pin")
    schemas = validators()
    pin = parse(load(pin_path, 16384))
    require(pin.keys() == {"anchor", "plan_hash", "files"}, "invalid pin fields")
    anchor = pin["anchor"]
    require(schemas["anchor"].is_valid(anchor), "invalid external anchor")
    disk_anchor = parse(load(folder / "anchor.json", 2048))
    require(schemas["anchor"].is_valid(disk_anchor) and disk_anchor == anchor, "anchor mismatch")
    manifest = load(folder / "plan.json", 65536)
    require(digest(manifest) == pin["plan_hash"], "approved plan changed")
    plan = parse(manifest)
    require(schemas["plan"].is_valid(plan), "invalid plan")
    tools, needs = graph(plan, anchor, pin["files"])
    steps = records(load(folder / "receipts.jsonl", 1024*1024), pin, plan["grant"], schemas,
                    algorithm=algorithm)
    complete, saved = replay(steps, tools, needs)
    files = {pin["files"][i]: expected for i, expected in saved.items()}
    inventory = set(files) | {"anchor.json", "plan.json", "receipts.jsonl"}
    for entry in folder.iterdir():
        require(entry.name in inventory, "unrecorded file")
        inventory.remove(entry.name)
    require(not inventory, "missing file")
    for name, expected in files.items():
        require(digest(load(folder / name, MAX_FILE)) == expected, "saved content mismatch")
    return {"complete": complete, "run": anchor["run"], "receipts": len(steps), "files": files,
            "algorithm": algorithm, "hardware_attested": False, "answer_accuracy_checked": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder")
    parser.add_argument("pin")
    algorithm_arg(parser)
    args = parser.parse_args()
    try:
        result = verify(args.folder, args.pin, algorithm=args.algorithm)
    except Rejected as exc:
        sys.exit("Evidence rejected: " + str(exc))
    except (OSError, ValueError, RecursionError, RuntimeError):
        sys.exit("Evidence rejected: unreadable or malformed input")
    print(json.dumps(result, indent=2))
    return 0 if result["complete"] else 2


if __name__ == "__main__":
    sys.exit(main())
