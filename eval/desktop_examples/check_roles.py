# SPDX-License-Identifier: MIT
"""Independently verify one plain-text split-model swarm conversation.

Use a stationary local evidence copy plus a separately trusted pin. Explicit
Swarm mode only. This narrow profile excludes routing probes, file access,
derived calculations, untrusted tool calls, and partially completed runs.
It binds the prompt, roles, requests per role, roster, drafts and final reply.
It cannot demonstrate weight identity, hardware attestation, overlapping
inference, human consent, the quality of a draft or the truth of an answer.
"""
import argparse
import io
import json
from pathlib import Path
import re
import sys

if __package__:
    from . import check_work as work
else:
    import check_work as work

from receipt_verifier.team_chat import chat_outputs
from receipt_verifier.verify import Rejected, require

digest = work.digest
ROLES = ("planner", "worker", "reviewer")
SCHEMA = "swarmos.split-chat.v1"
PROFILE = "unsupported split-chat profile"


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def fields(obj, names):
    require(type(obj) is dict and set(obj) == set(names.split()), PROFILE)


def identifier(value):
    require(type(value) is str and re.fullmatch("[a-f0-9]{64}", value), PROFILE)


def text(value, n=32000):
    require(type(value) is str and 0 < len(value) <= n and value.strip()
            and "\0" not in value, PROFILE)
    return value.encode("utf-8")


def commitments(pin, turn):
    fields(pin, "schema anchor prompt_sha256 guidance_sha256 mode workers routes models")
    require(pin["schema"] == SCHEMA and pin["mode"] == "swarm"
            and type(pin["workers"]) is int and 0 <= pin["workers"] <= 4, PROFILE)
    fields(pin["routes"], "planner worker reviewer")
    fields(pin["models"], "planner worker reviewer")
    for key in ("prompt_sha256", "guidance_sha256"):
        identifier(pin[key])
    routing, identities = {}, {}
    for key in ROLES:
        slot = pin["routes"][key]
        identifier(slot)
        meta = pin["models"][key]
        fields(meta, "label provider")
        for field in meta.values():
            text(field, 256)
            require(all(c.isprintable() for c in field), PROFILE)
        require(identities.setdefault(slot, meta) == meta, "one model ID has conflicting labels")
        routing[key] = slot
    require(digest(text(turn["prompt"], 2400)) == pin["prompt_sha256"], "prompt changed")
    base = digest(encode([routing["planner"], turn["prompt"], pin["mode"], None, pin["workers"],
                          pin["guidance_sha256"], pin["prompt_sha256"], "read-only-conversation"]))
    plan = digest(encode(["chat.routes.v1", base, routing]))
    policy = digest(encode(["no-tools/one-turn/review-each-external-transfer/v1", routing]))
    return plan, policy


def trace(rows, pin, turn):
    agents = turn["agents"]
    require(type(agents) is list and 1 <= len(agents) <= 4, PROFILE)
    n = len(agents)
    require(n == pin["workers"] if pin["workers"] else n >= 2, "wrong team size")
    roster = []
    outputs = [digest(text(turn["answer"]))]
    for agent in agents:
        fields(agent, "role task output")
        roster.append(dict(role=agent["role"], task=agent["task"], output=""))
        outputs.append(digest(text(agent["output"])))
    usage = turn["role_usage"]
    require(type(usage) is list and len(usage) == 3, "missing role records")
    require(turn["model"] == pin["models"]["reviewer"]["label"], "wrong answering model")
    ops = [r["tool_invocations"][0] for r in rows]
    require(all(len(r["tool_invocations"]) == 1 and r["rollback_pointer"] == "none" for r in rows),
            "non-chat operation")
    require(not any(t.endswith(".compute") or t in ("answer.arithmetic", "answer.csv")
                    for t in ops), "calculations need the checked-output profile")
    # Remove only the three validated credit records. Keep the signed ordering
    # of the original stream, including both permitted peer completion orders.
    start = ops.count("team.request")
    require(start in (1, 2), "wrong planner attempts")
    locations = (2 * start + 1, 2 * start + 2 * n + 2, len(rows) - 1)
    require(locations[-1] == locations[-2] + 3, "unexpected operation count")
    for key, at, calls, record in zip(ROLES, locations, (start, n, 1), usage):
        meta = pin["models"][key]
        credit = {"role": key.title(), "model": meta["label"],
                  "provider": meta["provider"], "calls": calls}
        require(record == credit and type(record["calls"]) is int, "wrong model or usage")
        require(ops[at] == "route." + key and rows[at]["status"] == "observed"
                and rows[at]["post_state_hash"] == digest(encode(credit)), "wrong role commitment")
    signed = chat_outputs([r for i, r in enumerate(rows) if i not in locations],
                          n, assignments=encode(roster), analysis=False)
    require(outputs == signed, "answer or draft changed")
    return {"workers": n, "models": len(set(pin["routes"].values())),
            "requests": start + n + 1, "answer_sha256": outputs[0]}


def verify_stream(data, pin, turn, algorithm):
    fields(turn, "id model role_usage prompt analysis agents answer anchor")
    require(turn["analysis"] is None, PROFILE)
    plan, policy = commitments(pin, turn)
    anchor = pin["anchor"]
    fields(anchor, "v run nonce public_key final_hash count")
    fields(turn["anchor"], "v run nonce public_key final_hash count")
    require(turn["anchor"] == anchor and turn["id"] == anchor["run"] and
            all(type(turn["anchor"][k]) is int for k in ("v", "count")), "wrong turn")
    require(type(anchor["count"]) is int and 10 <= anchor["count"] <= 18, PROFILE)
    work.pinned_checker(algorithm, anchor["public_key"])
    require(data.endswith(b"\n") and data.count(b"\n") == anchor["count"], "bad record count")
    chain = work.verify_receipts(io.BytesIO(data), algorithm=algorithm, plan_sha256=plan,
                                 policy_sha256=policy, **anchor)
    rows = [work.parse(bytes.fromhex(work.parse(raw)["body"])) for raw in data[:-1].split(b"\n")]
    return {**trace(rows, pin, turn), "verified": True, "algorithm": algorithm,
            "run": anchor["run"], "records": anchor["count"], "final_hash": chain["final_hash"],
            "hardware_attested": False, "facts_checked": False}


def verify(folder, pin_path, *, algorithm=work.SOFTWARE):
    folder, pin_path = Path(folder).absolute(), Path(pin_path).absolute()
    work.safe_directory(folder)
    work.safe_directory(pin_path.parent)
    require(folder not in pin_path.parents, "pin must be outside evidence folder")
    pin = work.parse(work.load(pin_path, 8192))
    turn = work.parse(work.load(folder / "turn.json", 512 * 1024))
    anchor = work.parse(work.load(folder / "anchor.json", 2048))
    require(encode(anchor) == encode(pin.get("anchor")), "stored anchor changed")
    return verify_stream(work.load(folder / "receipts.jsonl", 512 * 1024), pin, turn, algorithm)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("pin", type=Path)
    work.algorithm_arg(parser)
    args = parser.parse_args()
    try:
        result = verify(args.folder, args.pin, algorithm=args.algorithm)
    except (OSError, ValueError, Rejected, TypeError, KeyError, IndexError, RecursionError):
        print("Rejected split-model conversation.", file=sys.stderr)
        return 1
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
