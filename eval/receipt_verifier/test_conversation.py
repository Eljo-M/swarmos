# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

from hashlib import sha256
from io import BytesIO
import json
import unittest

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

if __package__:
    from .verify import DOMAIN, Frontier, Rejected, verify
else:
    from verify import DOMAIN, Frontier, Rejected, verify


def digest(text):
    return sha256(text.encode()).hexdigest()


class RoleTests(unittest.TestCase):
    def setUp(self):
        self.key = Ed25519PrivateKey.generate()
        self.pin = self.key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex()
        roles = ("Writer", "Reviewer", "lead")
        self.inputs = {r: digest("request "+r) for r in roles}
        self.outputs = {r: digest("answer "+r) for r in roles}
        self.turn = dict(kind="turn", requests=self.inputs, outputs=self.outputs,
                         plan_hash=digest("turn"), policy_proof=digest("policy"))
        self.notes = dict(kind="notes", requests={}, outputs=self.outputs, plan_hash=digest("notes"),
                          policy_proof=digest("user-approved-new-text-files"))
        self.steps = [self.request(r) for r in roles[:2]] + [self.answer(r) for r in roles[:2]]
        self.steps.extend([self.request("lead"), self.answer("lead")])

    def request(self, role):
        return (role+".request", "prepared", self.inputs[role], self.inputs[role])

    def answer(self, role):
        return (role+".answer", "observed", self.inputs[role], self.outputs[role])

    def inspect(self, spec, steps, strict=False, override=None):
        # Sign every variation from scratch to isolate semantic validation.
        previous = "0"*64
        roots = Frontier()
        lines = []
        for i, (tool, status, before, after) in enumerate(steps):
            body = dict(v=1, run="session", seq=i, nonce=digest("challenge"),
                        plan_hash=spec["plan_hash"], policy_proof=spec["policy_proof"],
                        pre_state_hash=before, post_state_hash=after,
                        previous=previous, status=status, rollback_pointer="none",
                        tool_invocations=[tool], merkle_root=roots.add(bytes.fromhex(after)).hex())
            raw = json.dumps(body).encode()
            previous = sha256(raw).hexdigest()
            lines.append(json.dumps(dict(body=raw.hex(), public_key=self.pin, alg="Ed25519-SW",
                                         signature=self.key.sign(DOMAIN+raw).hex())).encode())
        profile = None if strict else json.dumps(override or spec).encode()
        return verify(BytesIO(b"\n".join(lines)), v=1, run="session", nonce=digest("challenge"),
                      public_key=self.pin, count=len(lines), final_hash=previous, conversation=profile)

    def test_answer_order_and_single_turn(self):
        for events in (self.steps, self.steps[:2]+self.steps[2:4][::-1]+self.steps[4:]):
            self.assertEqual(self.inspect(self.turn, events)["records"], 6)
            with self.assertRaisesRegex(Rejected, "discontinuity"):
                self.inspect(self.turn, events, strict=True)
        single = self.turn | dict(requests={"lead": self.inputs["lead"]},
                                  outputs={"lead": self.outputs["lead"]})
        self.assertEqual(self.inspect(single, self.steps[-2:])["records"], 2)

    def test_role_substitution(self):
        for i in range(6):
            for change in ([], [self.steps[(i+1)%6]], [self.steps[i][:3]+(digest("wrong"),)]):
                with self.subTest(i=i, change=change), self.assertRaises(Rejected):
                    self.inspect(self.turn, self.steps[:i]+change+self.steps[i+1:])
        for key, value in (("kind", "anything"), ("policy_proof", digest("different")),
                           ("requests", {}), ("outputs", {"Reviewer": digest("other")}),
                           ("extra", True), ("plan_hash", digest("other"))):
            with self.subTest(key=key), self.assertRaises(Rejected):
                self.inspect(self.turn, self.steps, override=self.turn | {key: value})

    def test_separate_file_pairs(self):
        steps = []
        for role, file in [("lead", "Answer"), ("Writer", "Writer"), ("Reviewer", "Reviewer")]:
            data = self.outputs[role]
            steps.extend([("save."+file+".txt", "prepared", data, data),
                          ("readback."+file+".txt", "verified", data, data)])
        self.assertEqual(self.inspect(self.notes, steps)["conversation_scope"], "notes")
        for seq in (steps[:-1], steps[2:4]+steps[:2]+steps[4:], steps[:3]+steps[4:],
                    steps[:2]+steps[:2]+steps[4:], steps+steps[-2:]):
            with self.assertRaises(Rejected):
                self.inspect(self.notes, seq)
        with self.assertRaises(Rejected):
            self.inspect(self.notes | {"policy_proof": digest("other")}, steps)


if __name__ == "__main__":
    unittest.main()
