# SPDX-License-Identifier: MIT
"""Check a fresh one-text-answer conversation and derive the Unsloth wire digest.

This profile excludes history, tools, arithmetic substitution, analysis and
retries. Trust the pin separately. The digest of a reconstructed HTTP body
can be checked against a separate observer, but cannot prove delivery,
provider identity, tool settings on a remote host or hardware attestation.
"""
import argparse
import io
import json
from pathlib import Path
import sys

if __package__:
    from . import check_roles as roles
else:
    import check_roles as roles

work, require = roles.work, roles.require
digest, fields = work.digest, roles.fields
BAD = "unsupported solo chat evidence"


def canonical(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False,
                      separators=(",", ":"), allow_nan=False).encode("utf-8")


def verify_stream(data, pin, turn, *, algorithm=work.SOFTWARE):
    fields(pin, "schema anchor model prompt_sha256 guidance_sha256 system")
    fields(turn, "id model prompt analysis agents answer anchor")
    fields(pin["model"], "provider id label")
    require(pin["schema"] == "swarmos.solo-chat.v1" and
            pin["model"]["provider"] == "Local API", BAD)
    anchor = pin["anchor"]
    fields(anchor, "v run nonce public_key final_hash count")
    fields(turn["anchor"], "v run nonce public_key final_hash count")
    require(type(anchor["count"]) is int and anchor["count"] == 2 and
            type(anchor["v"]) is int and anchor["v"] == 1 and
            canonical(anchor) == canonical(turn["anchor"]) and
            turn["id"] == anchor["run"] and turn["agents"] == [] and
            turn["analysis"] is None, BAD)
    label, model_id = pin["model"]["label"], pin["model"]["id"]
    for sha in (model_id, pin["prompt_sha256"], pin["guidance_sha256"]):
        roles.identifier(sha)
    roles.text(label, 180)
    roles.text(pin["system"], 4096)
    prompt = digest(roles.text(turn["prompt"], 2400))
    require(turn["model"] == label and prompt == pin["prompt_sha256"], BAD)
    answer = digest(roles.text(turn["answer"]))
    work.pinned_checker(algorithm, anchor["public_key"])
    plan = digest(canonical([model_id, turn["prompt"], "single", None, 0,
                             pin["guidance_sha256"], prompt, "read-only-conversation"]))
    policy = digest(canonical(["no-tools", "Local API", model_id]))
    req = dict(model=label, stream=False, temperature=0.3, max_tokens=384, seed=126,
               messages=[dict(role="system", content=pin["system"]),
                         dict(role="user", content=turn["prompt"])])
    request = digest(canonical(req))
    require(data.endswith(b"\n") and data.count(b"\n") == 2, BAD)
    chain = work.verify_receipts(io.BytesIO(data), algorithm=algorithm, plan_sha256=plan,
                                 policy_sha256=policy, **anchor)
    expected = [("answer.request", "prepared", plan, request),
                ("answer.complete", "observed", request, answer)]
    for (tool, state, before, after), raw in zip(expected, data.splitlines(), strict=True):
        row = work.parse(bytes.fromhex(work.parse(raw)["body"]))
        require(row["tool_invocations"] == [tool] and row["status"] == state and
                row["pre_state_hash"] == before and row["post_state_hash"] == after and
                row["rollback_pointer"] == "none", BAD)
    return dict(verified=True, run=turn["id"], records=2, algorithm=algorithm,
                final_hash=chain["final_hash"], answer_sha256=answer,
                unsloth_body_sha256=digest(canonical(dict(req, enable_tools=False))),
                hardware_attested=False, facts_checked=False, provider_authenticated=False)


def verify(folder, pin_path, *, algorithm=work.SOFTWARE):
    folder, pin_path = Path(folder).absolute(), Path(pin_path).absolute()
    work.safe_directory(folder)
    work.safe_directory(pin_path.parent)
    require(folder not in pin_path.parents, BAD)
    pin = work.parse(work.load(pin_path, 16384))
    turn = work.parse(work.load(folder / "turn.json", 262144))
    anchor = work.parse(work.load(folder / "anchor.json", 2048))
    require(canonical(anchor) == canonical(pin["anchor"]), BAD)
    return verify_stream(work.load(folder / "receipts.jsonl", 65536),
                         pin, turn, algorithm=algorithm)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder")
    cli.add_argument("pin")
    work.algorithm_arg(cli)
    args = cli.parse_args()
    try:
        result = verify(args.folder, args.pin, algorithm=args.algorithm)
    except (OSError, ValueError, roles.Rejected, TypeError, KeyError, IndexError, RecursionError):
        sys.exit("Solo conversation evidence rejected.")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
