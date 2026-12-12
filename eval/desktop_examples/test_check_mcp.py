# SPDX-License-Identifier: MIT
"""Fresh offline signing keys and synthetic protocol results. No network."""
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

if __package__:
    from .check_mcp import verify
else:
    from check_mcp import verify


def raw(obj, ordered=False):
    return json.dumps(obj, ensure_ascii=False, sort_keys=not ordered,
                      separators=(",", ":")).encode()


def h(data):
    return sha256(data).hexdigest()


def sign(folder, anchor, plan_hash, policy, sequence, key):
    leaves = []
    previous, state = "0" * 64, plan_hash
    with (folder / "receipts.jsonl").open("wb") as f:
        for seq, (event, status, post) in enumerate(sequence):
            post = post or state
            leaves.append(sha256(b"\0" + bytes.fromhex(post)).digest())
            level = leaves[:]
            while len(level) > 1:
                level = [sha256(b"\1" + level[n] + level[n + 1]).digest() if n + 1 < len(level)
                         else level[n] for n in range(0, len(level), 2)]
            body = raw(dict(v=1, run=anchor["run"], nonce=anchor["nonce"], seq=seq,
                            plan_hash=plan_hash, policy_proof=policy, previous=previous,
                            pre_state_hash=state, post_state_hash=post, merkle_root=level[0].hex(),
                            tool_invocations=[event], rollback_pointer="none", status=status))
            signature = key.sign(b"SwarmOS/receipt/v1\0" + body)
            f.write(raw(dict(alg=getattr(key,"fixture_algorithm","Ed25519-SW"), body=body.hex(), public_key=anchor["public_key"],
                             signature=signature.hex())) + b"\n")
            previous, state = h(body), post
    anchor.update(count=len(sequence), final_hash=previous)
    (folder / "anchor.json").write_bytes(raw(anchor))


def fixture(root, mode="good", *, key=None):
    folder = root / "work-demo"
    folder.mkdir()
    key = key or Ed25519PrivateKey.generate()
    anchor = dict(v=1, run="demo", nonce=h(b"session"),
                  public_key=key.public_key().public_bytes_raw().hex())
    files, jobs, summaries, results, nodes, apps = [], [], [], [], [], []
    prep, writes = [], []
    for i, (role, version) in enumerate([("Audit", "2025-06-18"), ("Editor", "2026-07-28")]):
        endpoint = f"http://127.0.0.1:{8700 + (0 if mode == 'same_endpoint' else i)}/mcp"
        dest = h(raw(["destination-v1", {"Http": endpoint}]))
        apps.append("mcp-" + dest[:32])
        job = dict(role=role, task="Inspect " + role, tool="mcp", after=None)
        filename = f"{i+1:02}-{role}-mcp.json"
        tool = dict(slot=i, connection=str(i) * 32, label=role, destination=endpoint,
                    version=version, tool="lookup", arguments={"a": role, "z": i},
                    catalog_hash=h(b"catalog"), destination_hash=dest, schema_hash=h(b"schema"))
        call = h(raw(["desktop.work.mcp.v1", i, job, filename, tool], ordered=True))
        action = dict(tool="mcp", target=f"out-{i+1}", arguments_hash=call,
                      assertion=h(b"new-local-file/byte-readback/v1"), critical=mode != "no_gate")
        nodes.append(dict(id=f"task-{i+1}", agent=f"{role}-{i+1}", needs=[], actions=[action]))
        content = dict(type="text", text=f"Verified {role} ✓")
        result = dict(content=[content], structuredContent={"server": i}, isError=False)
        if i:
            result.update(resultType="complete")
        if mode == "interactive":
            result.update(inputRequests={})
        if mode == "error":
            result.update(isError=True)
        if mode == "image":
            content["type"] = "image"
        projection = dict(text=[content["text"]], structuredContent={"server": i})
        if mode == "bad_projection":
            projection.update(text=["not returned by the server"])
        data = (json.dumps(projection, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode()
        (folder / filename).write_bytes(data)
        files.append(filename)
        jobs.append(job)
        summaries.append(tool)
        results.append(result)
        prefix = f"work.{i}.mcp."
        prep.append((prefix + "prepare", "prepared", h(b"wrong") if mode == "bad_prepare" else call))
        writes.append([(prefix + "response", "observed", h(b"wrong") if mode == "bad_result" else h(raw(result))),
                       (prefix + "write", "prepared", h(data)), (prefix + "readback", "verified", h(data))])
    grant = dict(roots=["work-demo"], domains=["127.0.0.1"], apps=sorted(apps), tools=["mcp"],
                 critical=["external_send", "mcp", "mcp_call"], bytes=524288, cost_micros=0,
                 expires_utc_ms=1900000000000)
    if mode == "wide_grant":
        grant["domains"].append("example.org")
    plan = raw(dict(v=1, run="demo", revision=0, goal_hash=h(b"goal"), grant=grant, nodes=nodes))
    (folder / "plan.json").write_bytes(plan)
    stages = prep + writes[1] + writes[0]
    if mode == "serial":
        stages = [prep[0]] + writes[0] + [prep[1]] + writes[1]
    elif mode == "swap":
        stages[2], stages[5] = stages[5], stages[2]
    sequence = [("work.approve", "prepared", None)] + stages + [("work.complete", "verified", None)]
    sign(folder, anchor, h(plan), h(raw(grant)), sequence, key)
    pin = root / "pin.json"
    overlap = [dict(slot=0, entered_ns=1, released_ns=14), dict(slot=1, entered_ns=10, released_ns=12)]
    pin.write_bytes(raw(dict(anchor=anchor, files=files, jobs=jobs, mcp=summaries,
                             plan_hash=h(plan), responses=results, overlap=overlap)))
    return folder, pin


class CheckMcp(unittest.TestCase):
    def test_complete_reversed_finish_with_independent_timings(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = verify(*fixture(Path(tmp)))
            self.assertEqual(result["receipts"], 10)
            self.assertEqual(result["observed_handler_overlap_ns"], 2)
            self.assertFalse(result["timings_signed"])
            self.assertFalse(result["server_effects_verified"])

    def test_no_timing_claim_from_signed_order_alone(self):
        for mode in ("good", "serial"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                folder, pin = fixture(Path(tmp), mode)
                data = json.loads(pin.read_bytes())
                del data["overlap"]
                pin.write_bytes(raw(data))
                result = verify(folder, pin)
                self.assertIsNone(result["observed_handler_overlap_ns"])
                self.assertEqual(result["both_prepared_before_first_response"], mode == "good")

    def test_valid_signatures_cannot_rescue_inconsistent_evidence(self):
        for mode in ("serial", "bad_prepare", "bad_result", "bad_projection", "image",
                     "wide_grant", "same_endpoint", "no_gate", "error", "interactive", "swap"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                with self.assertRaises(ValueError):
                    verify(*fixture(Path(tmp), mode))

    def test_mutations(self):
        for mode in ("file", "unexpected", "slot", "role", "destination", "metadata", "swapped",
                     "wrong_anchor", "duplicate", "signature", "clock", "bool", "schema", "args"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                folder, pin = fixture(Path(tmp))
                data = json.loads(pin.read_bytes())
                if mode == "file":
                    (folder / data["files"][1]).write_bytes(b"modified")
                if mode == "unexpected":
                    (folder / "other").write_bytes(b"")
                if mode == "slot":
                    data["mcp"][0]["slot"] = 1
                if mode == "bool":
                    data["mcp"][0]["slot"] = False
                if mode == "role":
                    data["jobs"][0]["role"] = "Editor"
                if mode == "destination":
                    data["mcp"][1]["destination"] = "http://127.0.0.1:9999/mcp"
                if mode == "metadata":
                    data["responses"][0]["extra"] = "same projected file, different result"
                if mode == "schema":
                    data["mcp"][1]["schema_hash"] = h(b"revised")
                if mode == "args":
                    data["mcp"][1]["arguments"]["z"] = 7
                if mode == "swapped":
                    data["responses"].reverse()
                if mode == "wrong_anchor":
                    data["anchor"]["public_key"] = "00" * 32
                if mode == "signature":
                    ledger = folder / "receipts.jsonl"
                    first, rest = ledger.read_bytes().split(b"\n", 1)
                    ledger.write_bytes(raw(dict(json.loads(first), signature="00" * 64)) + b"\n" + rest)
                if mode == "clock":
                    data["overlap"][0]["released_ns"] = 10
                blob = raw(data)
                pin.write_bytes(b'{"jobs":[],' + blob[1:] if mode == "duplicate" else blob)
                with self.assertRaises(ValueError):
                    verify(folder, pin)


if __name__ == "__main__":
    unittest.main(verbosity=2)
