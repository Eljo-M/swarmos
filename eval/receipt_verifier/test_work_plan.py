# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Test independently reviewed commitments, not a desktop execution trace."""

from copy import deepcopy
from io import BytesIO
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

if __package__:
    from . import test_verify as signed
    from .verify import Rejected, verify
else:
    import test_verify as signed
    from verify import Rejected, verify


class WorkReview(unittest.TestCase):
    def setUp(self):
        self.signer = signed.ReceiptTests()
        self.signer.setUp()
        # Spell out the expected wire encoding independently of the verifier.
        self.policy = ('{"apps":[],"bytes":2048,"cost_micros":0,"critical":["external_send"],'
                       '"domains":[],"expires_utc_ms":9007199254740991,"roots":["workspace"],'
                       '"tools":["inspect","report"]}')
        grant = dict(reversed(list(json.loads(self.policy).items())))
        self.doc = dict(v=1, run="proof-A", goal_hash=signed.digest("review"),
                        revision=0, grant=grant, nodes=[])
        for name, tool, needs in [("left", "inspect", []), ("right", "inspect", []),
                                 ("join", "report", ["left", "right"])]:
            action = dict(tool=tool, target=name, critical=False,
                          arguments_hash=signed.digest(name), assertion=signed.digest("readback"))
            self.doc["nodes"].append(dict(id=name, agent=name, needs=needs, actions=[action]))
        self.plan = json.dumps(self.doc, indent=2) + "\n"

    def check(self, *, supplied=None, policy=None, edit=None, **options):
        rows, pin = self.signer.batch(edit, plan=self.plan, operation="work.observe",
                                      policy=self.policy if policy is None else policy)
        return verify(BytesIO(b"\n".join(rows)), **pin,
                      work_plan=(self.plan if supplied is None else supplied).encode(), **options)

    def test_wire_bytes_and_sorted_grant(self):
        result = self.check(plan_sha256=signed.digest(self.plan), policy_sha256=signed.digest(self.policy))
        self.assertEqual(result["work_nodes"], 3)
        self.assertEqual(result["plan_hash"], signed.digest(self.plan))
        self.assertEqual(result["work_grant_sha256"], signed.digest(self.policy))
        with self.assertRaisesRegex(Rejected, "plan digest"):
            self.check(supplied=self.plan.rstrip())
        with self.assertRaisesRegex(Rejected, "policy digest"):
            self.check(policy=json.dumps(self.doc["grant"], separators=(",", ":")))
        with self.assertRaisesRegex(Rejected, "policy digest"):
            self.check(edit={"policy_proof": signed.digest("different")})
        for key in ("plan_sha256", "policy_sha256"):
            with self.subTest(key=key), self.assertRaisesRegex(Rejected, "conflicts with review"):
                self.check(**{key: signed.digest("other")})

    def test_reject_invalid_graph_even_if_resigned(self):
        for path, value in [
            (("run",), "other"), (("revision",), False), (("revision",), 2**53),
            (("nodes", 1, "id"), "left"), (("nodes", 1, "needs"), ["join"]),
            (("nodes", 0, "needs"), ["left"]), (("nodes", 2, "needs"), ["unknown"]),
            (("nodes", 2, "needs"), ["left", "left"]), (("nodes", 0, "needs"), [[]]),
            (("nodes", 0, "actions"), []), (("nodes", 2, "actions", 0, "critical"), 0),
            (("nodes", 1, "actions", 0, "tool"), "external_send"),
            (("nodes", 1, "actions", 0, "arguments_hash"), "wrong"),
            (("grant", "cost_micros"), -1), (("grant", "cost_micros"), None),
            (("grant", "cost_micros"), False), (("grant", "cost_micros"), 2**53),
            (("grant", "bytes"), 1.5), (("grant", "extra"), "x"),
            (("grant", "tools"), ["inspect", "inspect", "report"]),
        ]:
            doc = deepcopy(self.doc)
            obj = doc
            for key in path[:-1]:
                obj = obj[key]
            obj[path[-1]] = value
            self.plan = json.dumps(doc)
            grant = json.dumps(doc["grant"], sort_keys=True, separators=(",", ":"))
            with self.subTest(path=path, value=value), self.assertRaises(Rejected):
                self.check(policy=grant)

    def test_cli_loads_the_reviewed_file_without_normalizing(self):
        rows, pin = self.signer.batch(plan=self.plan, policy=self.policy, operation="work.observe")
        with TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / "anchor.json").write_bytes(json.dumps(pin).encode())
            (folder / "receipts.jsonl").write_bytes(b"\n".join(rows))
            plan_file = folder / "plan.json"
            command = [sys.executable, "-B", str(Path(__file__).resolve().with_name("verify.py")),
                       "receipts.jsonl", "--anchor", "anchor.json", "--nonce", pin["nonce"],
                       "--work-plan", "plan.json", "--plan-sha256", signed.digest(self.plan)]
            plan_file.write_bytes(self.plan.encode())
            passed = subprocess.run(command, cwd=folder, check=True, capture_output=True, timeout=15)
            self.assertTrue(json.loads(passed.stdout)["work_plan_checked"])
            plan_file.write_bytes(self.plan.replace("\n", "\r\n").encode())
            failed = subprocess.run(command, cwd=folder, capture_output=True, timeout=15)
            self.assertEqual(failed.returncode, 1)
            self.assertEqual(json.loads(failed.stderr)["reason"], "work plan conflicts with review")

    def test_no_ambiguous_profile_or_duplicate_members(self):
        for key in ("conversation", "audit_plan"):
            with self.assertRaisesRegex(Rejected, "conflicting receipt profiles"):
                self.check(**{key: b"{}"})
        self.plan = self.plan.replace('"cost_micros": 0', '"cost_micros": 1, "cost_micros": 0')
        with self.assertRaisesRegex(Rejected, "duplicate"):
            self.check()
