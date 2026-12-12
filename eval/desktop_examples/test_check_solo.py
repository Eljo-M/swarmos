# SPDX-License-Identifier: MIT
"""Verify the isolated Studio test from a static copy. No model required."""
from copy import deepcopy
import hashlib
from pathlib import Path
import unittest

if __package__:
    from . import check_solo as check
else:
    import check_solo as check

ROOT = Path(__file__).parent / "unsloth28"
EV = ROOT / "evidence"
ALG = "ES256-TPM-PCP"


class TestSoloChat(unittest.TestCase):
    def setUp(self):
        self.data = (EV / "receipts.jsonl").read_bytes()
        self.pin = check.work.parse((ROOT / "pin.json").read_bytes())
        self.turn = check.work.parse((EV / "turn.json").read_bytes())

    def expect_rejection(self, data=None, pin=None, turn=None):
        with self.assertRaises(check.roles.Rejected):
            check.verify_stream(data if data is not None else self.data, pin or self.pin,
                                turn or self.turn, algorithm=ALG)

    def test_pinned_recording(self):
        self.assertEqual(hashlib.sha256((ROOT / "pin.json").read_bytes()).hexdigest(),
                         "7e75de50ef4f57c6ed5fbdddd041e2ef19edaedd2a08d0e9e58d8d21b3d82c05")
        result = check.verify(EV, ROOT / "pin.json", algorithm=ALG)
        self.assertTrue(result["verified"])
        self.assertFalse(result["hardware_attested"] or result["facts_checked"] or
                         result["provider_authenticated"])
        self.assertEqual(result["answer_sha256"], hashlib.sha256(b"5").hexdigest())
        lifecycle = check.work.parse((ROOT / "lifecycle.json").read_bytes())
        self.assertIn("Scoped request SHA-256 " + result["unsloth_body_sha256"], lifecycle["clean"])
        self.assertEqual(lifecycle["code"], 0)
        self.assertTrue(all(lifecycle[k] for k in ("unloaded", "revoked", "cleanup")))

    def test_chat_tamper(self):
        for field, changed in [("id", "0"*32), ("prompt", "Other prompt"), ("model", "other"),
                               ("agents", [{}]), ("answer", "6"), ("analysis", {}),
                               ("draft", "5"), ("check", "computed")]:
            with self.subTest(field=field):
                self.expect_rejection(turn={**self.turn, field: changed})

    def test_changed_inputs(self):
        for field in ("system", "prompt_sha256", "guidance_sha256"):
            with self.subTest(field=field):
                self.expect_rejection(pin={**self.pin, field: "a"*64})
        pin = deepcopy(self.pin)
        pin["model"]["id"] = "b"*64
        self.expect_rejection(pin=pin)
        pin = deepcopy(self.pin)
        pin["model"]["label"] = "other"
        self.expect_rejection(pin=pin, turn={**self.turn, "model": "other"})

    def test_broken_chain(self):
        a, b = self.data.splitlines(keepends=True)
        for raw in (a, b, b+a, a+a, a+b+b, a+b[:-1]):
            self.expect_rejection(data=raw)
        with self.assertRaises(check.roles.Rejected):
            check.verify(EV, ROOT / "pin.json")


if __name__ == "__main__":
    unittest.main()
