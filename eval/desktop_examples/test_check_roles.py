# SPDX-License-Identifier: MIT
"""A real two-GGUF conversation. No server, model, TPM or network required."""
from copy import deepcopy
import json
from pathlib import Path
import unittest

if __package__:
    from . import check_roles as check
else:
    import check_roles as check

ROOT = Path(__file__).parent / "roles26"
EV = ROOT / "evidence"
ALG = "ES256-TPM-PCP"


class TestSplitChat(unittest.TestCase):
    def setUp(self):
        self.raw = (EV / "receipts.jsonl").read_bytes()
        self.pin = check.work.parse((ROOT / "pin.json").read_bytes())
        self.turn = check.work.parse((EV / "turn.json").read_bytes())

    def test_real_split(self):
        result = check.verify(EV, ROOT / "pin.json", algorithm=ALG)
        self.assertTrue(result["verified"])
        for key in ("facts_checked", "hardware_attested"):
            self.assertFalse(result[key])
        self.assertEqual([result[k] for k in ("workers", "models", "requests", "records")],
                         [2, 2, 4, 12])
        with self.assertRaises(check.Rejected):
            check.verify(EV, ROOT / "pin.json")

    def test_tampered_envelopes(self):
        lines = self.raw.splitlines()
        for i, line in enumerate(lines):
            obj = json.loads(line)
            sig = obj["signature"]
            obj["signature"] = ("0" if sig[0] != "0" else "1") + sig[1:]
            parts = lines.copy()
            parts[i] = check.encode(obj)
            with self.subTest(row=i), self.assertRaises(check.Rejected):
                check.verify_stream(b"\n".join(parts) + b"\n", self.pin, self.turn, ALG)

    def test_changed_claims(self):
        cases = [
            (("prompt",), "a different goal"),
            (("model",), "impostor"),
            (("answer",), self.turn["answer"] + " "),
            (("agents", 0, "output"), "invented draft"),
            (("agents", 1, "task"), "a new task"),
            (("agents", 1, "role"), "Editor"),
            (("role_usage", 1, "calls"), 1),
            (("role_usage", 2, "calls"), True),
            (("role_usage", 0, "provider"), "untrusted"),
            (("role_usage", 2, "model"), "impostor"),
            (("anchor", "count"), 11),
            (("analysis",), {}),
        ]
        for path, value in cases:
            turn = deepcopy(self.turn)
            cur = turn
            for name in path[:-1]:
                cur = cur[name]
            cur[path[-1]] = value
            with self.subTest(path=path), self.assertRaises(check.Rejected):
                check.verify_stream(self.raw, self.pin, turn, ALG)
        for role in check.ROLES:
            pin = deepcopy(self.pin)
            pin["routes"][role] = "0" * 64
            with self.subTest(role=role), self.assertRaises(check.Rejected):
                check.verify_stream(self.raw, pin, self.turn, ALG)

    def test_trace_rejects_false_boundaries(self):
        rows = [check.work.parse(bytes.fromhex(json.loads(line)["body"]))
                for line in self.raw.splitlines()]
        for index in (3, 8, 11):
            other = deepcopy(rows)
            other[index]["post_state_hash"] = "0" * 64
            with self.subTest(index=index), self.assertRaises(check.Rejected):
                check.trace(other, self.pin, self.turn)
        # A misspelled operation must not be ignored even if all other
        # signed commitments are well-formed.
        rows[3]["tool_invocations"] = ["route.worker"]
        with self.assertRaises(check.Rejected):
            check.trace(rows, self.pin, self.turn)


if __name__ == "__main__":
    unittest.main()
