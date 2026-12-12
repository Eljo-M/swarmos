# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

from hashlib import sha256
from io import BytesIO
import json
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

if __package__:
    from .capture import tree
    from .verify import Frontier, MAX_LINE, Rejected, consume, parse, verify
else:
    from capture import tree
    from verify import Frontier, MAX_LINE, Rejected, consume, parse, verify


def digest(value):
    return sha256(value.encode()).hexdigest()


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        self.key = Ed25519PrivateKey.generate()
        self.public = self.key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex()

    def batch(self, edit=None, domain=b"SwarmOS/receipt/v1\0"):
        states = [digest(str(i)) for i in range(6)]
        previous = "0" * 64
        lines = []
        for seq in range(5):
            body = dict(v=1, run="proof-A", seq=seq, nonce=digest("challenge"),
                        plan_hash=digest("plan"), pre_state_hash=states[seq],
                        post_state_hash=states[seq+1], tool_invocations=["capture"],
                        policy_proof=digest("policy"), rollback_pointer="none",
                        previous=previous, merkle_root=tree(states[1:seq+2]), status="observed")
            if seq == 1 and edit:
                body.update(edit)
            # Space, indentation and insertion order are part of the signed bytes.
            raw = json.dumps(body, indent=1).encode()
            previous = sha256(raw).hexdigest()
            lines.append(json.dumps(dict(alg="Ed25519-SW", public_key=self.public,
                                         body=raw.hex(), signature=self.key.sign(domain + raw).hex())).encode())
        return lines, dict(public_key=self.public, final_hash=previous, nonce=digest("challenge"),
                           run="proof-A", count=5, v=1)

    def check(self, lines, pin):
        return verify(BytesIO(b"\r\n".join(lines)), **pin)

    def test_exact_bytes(self):
        lines, pin = self.batch()
        self.assertEqual(self.check(lines, pin)["records"], 5)
        obj = json.loads(lines[1])
        obj["body"] = json.dumps(json.loads(bytes.fromhex(obj["body"]))).encode().hex()
        lines[1] = json.dumps(obj).encode()
        with self.assertRaisesRegex(Rejected, "signature"):
            self.check(lines, pin)

    def test_signed_inconsistencies(self):
        for k, v in [("seq", True), ("seq", 2), ("v", 1.0), ("run", "x"),
                     ("previous", digest("bad")), ("merkle_root", digest("bad")),
                     ("pre_state_hash", digest("bad")), ("post_state_hash", "AA" * 32),
                     ("nonce", digest("other")), ("plan_hash", digest("other")),
                     ("status", "success"), ("rollback_pointer", "\n"), ("policy_proof", "x"),
                     ("tool_invocations", []), ("tool_invocations", [1]),
                     ("tool_invocations", ["a"]*9), ("tool_invocations", ["a"*257]),
                     ("rollback_pointer", "a"*257), ("rollback_pointer", "a"*16500),
                     ("tool_invocations", ["a\u200bb"]), ("extra", "value")]:
            with self.subTest(field=k), self.assertRaises(Rejected):
                self.check(*self.batch({k: v}))

    def test_anchors(self):
        lines, pin = self.batch()
        for k, v in [("public_key", digest("other")), ("public_key", "01" + "00"*31),
                     ("nonce", digest("other")), ("run", "x"), ("count", True),
                     ("final_hash", digest("other")), ("count", 4), ("count", 6), ("v", True)]:
            with self.subTest(field=k), self.assertRaises(Rejected):
                self.check(lines, pin | {k: v})
        with self.assertRaises(Rejected):
            self.check(*self.batch(domain=b"SwarmOS/receipt/v2\0"))

    def test_stream_edits(self):
        lines, pin = self.batch()
        for bad in [[], lines[:-1], lines[::-1], lines[1:], lines + lines,
                    lines[:2]+lines[1:], [lines[0], b""] + lines[1:], [b"x" * (MAX_LINE + 1)]]:
            with self.assertRaises(Rejected):
                self.check(bad, pin)

    def test_envelope(self):
        lines, pin = self.batch()
        for k, v in [("signature", "00"*64), ("alg", "none"), ("public_key", digest("other")),
                     ("body", "0"), ("body", "FF"), ("signature", "ab " * 64)]:
            changed = json.dumps(json.loads(lines[0]) | {k: v}).encode()
            with self.subTest(field=k), self.assertRaises(Rejected):
                self.check([changed] + lines[1:], pin)
        for raw in [b'{"x":1,"x":2}', b'{"x":1,"\xff":2}', b'{"x":1,"\\u0078":2}']:
            with self.assertRaises(Rejected):
                parse(raw, {"x"})

    def test_frontier(self):
        frontier, leaves = Frontier(), []
        for size in range(1, 258):
            leaves.append(digest(str(size)))
            self.assertEqual(tree(leaves), frontier.add(bytes.fromhex(leaves[-1])).hex())
            self.assertEqual(len(frontier.trees), size.bit_count())

    def test_concurrent_consumption(self):
        with TemporaryDirectory() as tmp:
            db = Path(tmp) / "ledger.sqlite"
            def attempt(i):
                try:
                    consume(db, digest("same challenge"), digest(str(i)))
                    return 1
                except Rejected:
                    return 0
            with ThreadPoolExecutor(max_workers=8) as pool:
                self.assertEqual(sum(pool.map(attempt, range(16))), 1)
            self.assertEqual(attempt(17), 0)
            consume(db, digest("new challenge"), digest("new run"))


if __name__ == "__main__":
    unittest.main()
