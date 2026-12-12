# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import unittest

if __package__:
    from .verify import Rejected, verify
else:
    from verify import Rejected, verify


VECTOR = Path(__file__).with_name("vectors")
PROFILE = "ES256-TPM-PCP"


class SignaturePolicy(unittest.TestCase):
    def setUp(self):
        self.pin = json.loads((VECTOR / "anchor.json").read_bytes())
        self.row = json.loads((VECTOR / "receipt.jsonl").read_bytes())

    def check(self, row, algorithm=PROFILE, **overrides):
        return verify(BytesIO(json.dumps(row).encode()), algorithm=algorithm,
                      **(self.pin | overrides))

    def test_observation_is_not_remote_attestation(self):
        report = self.check(self.row)
        self.assertTrue(report["verified"])
        self.assertFalse(report["hardware_attested"])
        self.assertEqual(report["algorithm"], PROFILE)
        self.assertEqual(report["final_state"], report["initial_state"])
        raw = bytes.fromhex(self.row["body"])
        self.assertEqual(sha256(raw).hexdigest(),
                         "8159630e5bb11a679f58a217e66cf47e820ec36380e52b6e8c4065a898cf0f55")
        facts = json.loads((VECTOR / "provider.json").read_bytes())
        encoded = json.dumps(facts, sort_keys=True, separators=(",", ":")).encode()
        self.assertEqual(sha256(encoded).hexdigest(), json.loads(raw)["policy_proof"])

    def test_policy_is_external(self):
        for label in ("Ed25519-SW", "ES256", "", None):
            with self.subTest(label=label), self.assertRaises(Rejected):
                self.check(self.row, algorithm=label)
            with self.assertRaises(Rejected):
                self.check(self.row | {"alg": label})
        with self.assertRaisesRegex(Rejected, "challenge"):
            self.check(self.row, nonce="00"*32)
        with self.assertRaises(Rejected):
            self.check(self.row | {"public_key": "04" + "00"*64})

    def test_reject_invalid_points(self):
        for point in ("04" + "00"*64, "04" + "ff"*64, "02" + "11"*32):
            with self.subTest(point=point), self.assertRaises(Rejected):
                self.check(self.row | {"public_key": point}, public_key=point)

    def test_review_pins_for_platform_signature(self):
        body = json.loads(bytes.fromhex(self.row["body"]))
        pins = dict(plan_sha256=body["plan_hash"], policy_sha256=body["policy_proof"])
        self.assertTrue(self.check(self.row, **pins)["verified"])
        for field in pins:
            changed = pins | {field: sha256(b"different review").hexdigest()}
            with self.subTest(field=field), self.assertRaisesRegex(Rejected, "reviewed"):
                self.check(self.row, **changed)

    def test_signature_bits(self):
        signature = int(self.row["signature"], 16)
        for bit in range(512):
            changed = f"{signature ^ (1 << bit):0128x}"
            with self.subTest(bit=bit), self.assertRaisesRegex(Rejected, "signature"):
                self.check(self.row | {"signature": changed})
        with self.assertRaises(Rejected):
            self.check(self.row | {"signature": "00"*64})


if __name__ == "__main__":
    unittest.main()
